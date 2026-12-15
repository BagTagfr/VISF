#![allow(dead_code)]
//! Verified RVAs, prologue byte checks, safe title memory reads, ped-pool iteration,
//! and model-record resolution for `game_scarlett_master.exe` (Xbox Series X 1.0.2.1).

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use crate::math::{Vec3, unpack_world_pos};

pub static BASE: AtomicUsize = AtomicUsize::new(0);
static SPEECH_API_VERIFIED: AtomicBool = AtomicBool::new(false);

#[inline]
pub fn speech_api_verified() -> bool {
    SPEECH_API_VERIFIED.load(Ordering::Acquire)
}

// --- Verified detours (zero conflict with first-person, classic-mode, undress, swap) ---
/// `crSkeleton::Update(crSkeleton*)` (`0x144DA4DB0`).
pub const RVA_CR_SKELETON_UPDATE: usize = 0x04DA_4DB0;
pub const ENTRY_CR_SKELETON_UPDATE: &[u8] = &[0x56, 0x57, 0x48, 0x83, 0xEC, 0x28];

/// `crSkeleton::PoseAndUpdateFused(crSkeleton*, crFrameData*, u16*)` (`0x144DA5740`).
/// Main per-frame ped animation worker entry (`0x142BB4390` & `0x1448AB3F0`) that writes BOTH
/// local (`pose_buf + slot*0x30`) and object (`pose_buf + N*0x30 + 0x30 + slot*0x30`) transforms.
pub const RVA_CR_SKELETON_POSE_UPDATE: usize = 0x04DA_5740;
pub const ENTRY_CR_SKELETON_POSE_UPDATE: &[u8] =
    &[0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53];

/// `crExpressions::ProcessAll(crExpressions*, crFrameProxy*, expr_ctx*, scratch*, u32, usize)` (`0x14011B580`).
/// Evaluates Rockstar's `FaceEngine` facial rig expressions & GPU `MorphShape` weights from `crFrame`
/// (`[frame_proxy + 0x08] = crSkeleton*`, `[frame_proxy + 0x20] = crFrame*`).
pub const RVA_CR_EXPR_PROCESS_ALL: usize = 0x0011_B580;
pub const ENTRY_CR_EXPR_PROCESS_ALL: &[u8] = &[
    0x55, 0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x78,
];

/// `crSkeleton::ComputeUnremappedBoneObjectTransform(crSkeleton*, Transform48* out, i32 bone_idx)` (`0x144DA5AE0`).
pub const RVA_COMPUTE_BONE_OBJ: usize = 0x04DA_5AE0;
pub const ENTRY_COMPUTE_BONE_OBJ: &[u8] = &[0x56, 0x57, 0x48, 0x81, 0xEC, 0xA8, 0x00, 0x00, 0x00];

/// `smhGroomInstance::UpdateBBox(groom, out_bbox, skel, lod, expand)` (`0x144EDDD90`).
/// Sole per-frame updater of `groom[+0x60..+0x6B]` (packed FP16 quantization AABB used by
/// `smh_pose_0CS_UpdatePosePosition` and `smh_draw_64CS_VisHair`).
pub const RVA_SMH_UPDATE_BBOX: usize = 0x04ED_DD90;
pub const ENTRY_SMH_UPDATE_BBOX: &[u8] =
    &[0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC, 0x90, 0x00, 0x00, 0x00];

/// `smhGroomInstance::PackBBox(groom, min_vec4, max_vec4)` (`0x144EDE010`).
pub const RVA_SMH_PACK_BBOX: usize = 0x04ED_E010;
pub const ENTRY_SMH_PACK_BBOX: &[u8] =
    &[0xC5, 0xF8, 0x28, 0x02, 0xC5, 0xE8, 0x57, 0xD2, 0xC4, 0xC1, 0x78, 0x28, 0x08];

/// `smhGroom::ComputeSkinnedBBox(out_bbox, asset, skel, out_sec, out_scale, has_extra)` (`0x144EDE150`).
pub const RVA_SMH_COMPUTE_BBOX: usize = 0x04ED_E150;
pub const ENTRY_SMH_COMPUTE_BBOX: &[u8] =
    &[0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53];

/// `smhGroomInstance::BuildSimDispatch(groom, out_dispatch)` (`0x1451FC540`, sole caller `0x142BD4920`).
/// Populates the per-frame GPU strand-hair simulation dispatch struct:
/// - `[out_dispatch + 0xE8] & 0x02`: enables GPU `smh_sim` compute solver (when clear, routes natively through `smh_pose`).
/// - `[out_dispatch + 0xEA] & 0x40`: continue simulation state (when clear, resets hair simulation cleanly).
/// Exact 14-byte RIP-free prologue (`push r15..rbx; sub rsp, 0x60`).
pub const RVA_SMH_BUILD_SIM_DISPATCH: usize = 0x051F_C540;
pub const ENTRY_SMH_BUILD_SIM_DISPATCH: &[u8] =
    &[0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x60];

/// `CAnimDirectorComponentSecMo::SyncNodeFlags(ctx, node)` (`0x142BA5D80`, called every frame via `0x142B9A8F0`).
/// Reads `[comp + 0x184/0x188]` (cloth/secmo LOD), `[comp + 0x18C]` (weight), and `[comp + 0x1F0]` bits `2..6`
/// to synchronize `crmtNodeCloth` / `crmtNodeSecondaryMotion` into simulated vs pure skinned mode.
/// Exact 17-byte RIP-free prologue (`push rsi..rbx; sub rsp, 0x30; mov rdi, rcx; mov rsi, rdx; mov rcx, [rdx+0x40]`).
pub const RVA_SECMO_SYNC_NODE_FLAGS: usize = 0x02BA_5D80;
pub const ENTRY_SECMO_SYNC_NODE_FLAGS: &[u8] = &[
    0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x30, 0x48, 0x89, 0xCF, 0x48, 0x89, 0xD6, 0x48, 0x8B, 0x4A, 0x40,
];

/// `CAnimDirectorComponentSecMo::InitNodeFlags(ctx, node)` (`0x142BA64C0`, called on cloth/outfit rebuild via `0x142B98FD0`).
/// Reads `[comp + 0x1F0]` bits `2..6` to initialize `crmtNodeCloth` / `crmtNodeSecondaryMotion` enable bits.
/// Exact 14-byte RIP-free prologue (`push rsi..rbx; sub rsp, 0x28; mov rbx, [rcx]; mov rsi, rdx`).
pub const RVA_SECMO_INIT_NODE_FLAGS: usize = 0x02BA_64C0;
pub const ENTRY_SECMO_INIT_NODE_FLAGS: &[u8] =
    &[0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x28, 0x48, 0x8B, 0x19, 0x48, 0x89, 0xD6];

/// `camManager::PropagateFrame(camFrame*)` (`0x140F51CB0`).
/// (`first-person` patches the call site at `0x00C6_CB20`, NOT this function's entry.)
pub const RVA_PROPAGATE_FRAME: usize = 0x00F5_1CB0;
pub const ENTRY_PROPAGATE_FRAME: &[u8] = &[0x56, 0x57, 0x48, 0x81, 0xEC, 0xF8, 0x00, 0x00, 0x00];

/// `aud_speech_line_play_q(line, params) -> u64` (`0x141AA9BB0`).
pub const RVA_AUD_SPEECH_PLAY: usize = 0x01AA_9BB0;
pub const ENTRY_AUD_SPEECH_PLAY: &[u8] = &[0x41, 0x57, 0x41, 0x56, 0x41, 0x55];

/// `CConversationDirector::Update(CConversationDirector*)` (`0x140AD6640`, verified against 1.0.2.1).
/// Sole caller `0x140AD64F0..0x140AD6522` acquires/releases its own lock around this call, so returning
/// early while `MISSION_PAUSED` is true is 100% self-contained and freezes scripted speech timelines
/// (`ig7_crash1..4`) cleanly. Exact 8-byte prologue stops before `call 0x140AD6890` (zero RIP-rel).
pub const RVA_CONV_DIR_UPDATE: usize = 0x00AD_6640;
pub const ENTRY_CONV_DIR_UPDATE: &[u8] = &[0x56, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x89, 0xCE];

/// `CAnimSceneManager::Update()` (`0x143155FF0`, verified against 1.0.2.1).
/// Sole caller `0x143155700` (`mode == 8`) already skips `0x143155FF0` when `g_AnimSceneManager == 0`.
/// Skipping `CAnimSceneManager::Update()` (instead of per-scene `CAnimScene::Update` `0x143156430`)
/// avoids `0x143156250` wiping `m_Scenes` count to 0 while paused, keeping Mandy's cigar-box `CAnimScene`
/// and Bert's crash `CAnimScene` 100% intact for a seamless Pipework resume on scene exit.
/// Exact 7-byte prologue stops before `call 0x14161C490` (zero RIP-rel).
pub const RVA_ANIM_SCENE_MGR_UPDATE: usize = 0x0315_5FF0;
pub const ENTRY_ANIM_SCENE_MGR_UPDATE: &[u8] = &[0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x30];

/// `CAnimSceneManager::UpdateStage(u32 stage)` (`0x143158910`, verified against 1.0.2.1).
/// Sole caller `0x14220CA64` holds no lock; `0x143158910` acquires/releases its own lock internally
/// and iterates active `CAnimScene`s pushing entity transforms onto `CPed`s and `CObject`s (`0x143149B50`).
/// Skipping while `is_engine_paused()` stops Pipework's `CAnimScene` from pulling Mandy away from the anchor.
/// Exact 11-byte prologue stops before `lea rcx, [rip + 0x4EAA6F6]` (zero RIP-rel).
pub const RVA_ANIM_SCENE_UPDATE_STAGE: usize = 0x0315_8910;
pub const ENTRY_ANIM_SCENE_UPDATE_STAGE: &[u8] =
    &[0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x28, 0x89, 0xCB];

/// `CAnimSceneManager::UpdateEventsStage(u32 stage)` (`0x140BB47E0`, verified against 1.0.2.1).
/// Called 17 times per frame across phases 0..8 (`0x140BB47C0`, `0x14209FDB0`, `0x143F6AED0`,
/// `0x143FB50D0`, `0x1431586F0`, `0x143158700`, `0x143156280`) OUTSIDE `CAnimSceneManager::Update`.
/// First drains the global main-thread deferred callback queue (`[0x14A9ECAC8 + 0x1D8]`, inlined
/// copy of `0x140C387B0`), then executes `CAnimScenePlayAnimEvent::OnUpdate` (`0x140661330`) &
/// `CAnimScenePlayObjectAnimEvent::OnUpdate` (`0x140661620`) on `g_AnimSceneManager` (`0x148003108`),
/// and tail-calls `0x143156970(stage)`. While paused, our hook still calls `0x140C387B0()` so the
/// global deferred callback queue drains cleanly every frame, then returns early before `0x143156930`.
/// Exact 10-byte prologue stops before `mov rdi, [rip + 0x9E382D7]` (zero RIP-rel).
pub const RVA_ANIM_SCENE_EVENTS_STAGE: usize = 0x00BB_47E0;
pub const ENTRY_ANIM_SCENE_EVENTS_STAGE: &[u8] =
    &[0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x20];

/// `CAnimSceneEntity::UpdateAllStages(u32 stage)` (`0x14552D250`, verified against 1.0.2.1).
/// Sole caller `0x143156970(stage)` (reached directly for stages 0, 1, 8 from `0x1406D8CCA`,
/// `0x143158461`, `0x143158525`, `0x143158698`). Iterates the active `CAnimSceneEntity` linked
/// list (`0x148002EF8`) calling `entity->UpdateStage(stage)` (`vtable + 0x50`). Its own first check
/// (`cmp byte ptr [0x14AB5CDB0], 0; jne ret`) returns early when paused, so returning early here is
/// 100% lock-free and preserves `0x143156970`'s internal flag bookkeeping.
/// Exact 7-byte prologue stops before `cmp byte ptr [rip + 0x562FB53], 0` (zero RIP-rel).
pub const RVA_ANIM_SCENE_ENTITY_STAGE: usize = 0x0552_D250;
pub const ENTRY_ANIM_SCENE_ENTITY_STAGE: &[u8] = &[0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x20];

/// Global main-thread deferred callback queue drain (`0x140C387B0`, verified against 1.0.2.1).
/// Drains `[0x14A9ECAC8 + 0x1D8]` (enqueued by 137 engine callers via `0x140242550`, including
/// short-lived worker-thread cleanup callbacks). MUST NEVER be detoured/blocked — holding raw
/// pointers in this ring buffer across a pause causes UAF crashes (`+0x5229417`) upon resume.
/// Verified here so `hook_anim_scene_events_stage` can call it directly while paused.
pub const RVA_ANIM_SCENE_DRAIN_CMDS: usize = 0x00C3_87B0;
pub const ENTRY_ANIM_SCENE_DRAIN_CMDS: &[u8] = &[0x56, 0x48, 0x83, 0xEC, 0x20];

/// `aiTaskTree::UpdateTask(aiTaskTree* tree, aiTask* task, f32 dt) -> i32` (`0x14044BE70`,
/// verified against 1.0.2.1). Called for every primary, secondary, and motion `CTask` on both
/// `aiTaskTree` (`0x1452820A0`) and `CTaskTreePed` (`0x14528229C`). `[task + 0x10]` is `CEntity*`
/// (`CPed*`, verified at `0x1450B2022` & `0x140DF251B`). Returning `0` (`FSM_Continue`) ONLY for
/// our 2 locked scene/modal actors freezes Mandy's Pipework `CTask` (`CTaskAnimScene`, locomotion,
/// navmesh, scenario, ambient idle) in place without deleting or aborting any task and without
/// racing parallel worker threads.
/// Exact 12-byte prologue (8 register pushes, zero RIP-rel).
pub const RVA_AI_TASK_UPDATE: usize = 0x0044_BE70;
pub const ENTRY_AI_TASK_UPDATE: &[u8] =
    &[0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53];

/// `fwAnimDirector::UpdateSecondaryMotion(fwAnimDirector*, f32 dt, void*)` (`0x144EECDC0`, verified
/// against 1.0.2.1). Only 2 callers (`0x142BA92C2` and `0x142BB457B` right AFTER
/// `crSkeleton::PoseAndUpdateFused` at `0x142BB4564`). `[anim_dir + 0x00]` is `CEntity*` (`CPed*`,
/// verified at `0x144FB239B`). When SecMo is active it runs Stage 4 (updating `CAnimDirectorComponentSecMo`
/// cloth/secmo & `[secmo + 0xC8]` body colliders); when SecMo is inactive it jumps to `0x14007A7D0`
/// which zeroes `[secmo + 0xC4] = 0` so stale colliders are never uploaded to `smh_pose`/`smh_sim`.
/// Exact 9-byte RIP-free prologue.
pub const RVA_ANIM_DIR_UPDATE_MOTION: usize = 0x04EE_CDC0;
pub const ENTRY_ANIM_DIR_UPDATE_MOTION: &[u8] = &[0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x78];

/// Global `u8` component-type index for `CAnimDirectorComponentSecMo` (`0x14AB83D80`, verified at
/// `0x1403B0D13`, `0x144EECDEC`, and `0x144EECFA4`). Used with `fwAnimDirector`'s 6-slot type table
/// at `[anim_dir + 0x18 + type*6]` (`0x1E` = empty) -> `[anim_dir + 0xA0 + slot*8]` (`secmo_comp`),
/// where `[secmo_comp + 0xC4]` is `u32 m_ColliderCount` zeroed by `0x14007A7D0` when SecMo is off.
pub const RVA_SECMO_COMP_TYPE: usize = 0x0AB8_3D80;

/// `CPed::SetMatrix(CPed*, const Mat34V*, u8 updPhys, u8 updBounds, u8 warp)` (`0x14506E300`,
/// `CPed` vtable `+0x170`, verified against 1.0.2.1). Exact 10-byte RIP-free prologue.
pub const RVA_PED_SET_MATRIX: usize = 0x0506_E300;
pub const ENTRY_PED_SET_MATRIX: &[u8] = &[0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x30];

/// `CEntity::SetPosition(CEntity*, const Vec3V*, u8 updPhys, u8 updBounds, u8 warp)` (`0x1452AE150`,
/// `CPed` vtable `+0x178`, verified against 1.0.2.1). Exact 16-byte RIP-free prologue.
pub const RVA_ENTITY_SET_POSITION: usize = 0x052A_E150;
pub const ENTRY_ENTITY_SET_POSITION: &[u8] = &[
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x58,
];

/// Every-frame main-thread streaming-safe tick (`0x140C4CE10`, verified against 1.0.2.1 &
/// `swap/wears.rs` `EVERY_FRAME_TARGET`). Called every single frame from `0x1421F1FE4` (where
/// `swap/wears.rs` redirects the call site and calls `0x140C4CE10` directly — zero conflict!).
/// Safe window for `RVA_LOAD_LOOK` (`0x145BAFA20`) with zero `[0x14764B400 + 0x0C]` worker race.
/// 11-byte entry (`sub rsp, 0x28; mov rax, [rip + 0x08D5DF15]`), RIP-relative disp32 at offset 7.
pub const RVA_EVERY_FRAME_STREAM: usize = 0x00C4_CE10;
pub const ENTRY_EVERY_FRAME_STREAM: &[u8] = &[0x48, 0x83, 0xEC, 0x28, 0x48, 0x8B, 0x05, 0x15, 0xDF, 0xD5, 0x08];
pub const RIP_REL_EVERY_FRAME_STREAM: &[usize] = &[7];

/// Pure RAGE script timer native wrappers (verified against 1.0.2.1):
/// - `GET_GAME_TIMER` (`0x143E85810`, hash `0x582C0998B0981713`) -> reads `sm_GameClock.timeMs` (`0x14ABBEF40`)
/// - `GET_UNSCALED_GAME_TIMER` (`0x143E857D0`, hash `0xDEFC528DB7C473AB`) -> reads `sm_UnscaledClock.timeMs` (`0x14A943768`)
/// - `GET_FRAME_COUNT` (`0x143E85700`, hash `0x030EFF3E882056A7`) -> reads `sm_GameClock.frameCount` (`0x14ABBEF44`)
/// - `GET_GAME_TIMER_IN_SECONDS` (`0x143E87170`, hash `0x7F4740FDD1FC90FB`) -> reads `sm_GameClock.timeMs / 1000`
/// Detouring ONLY these script native wrappers (NEVER `fwTimer::Update`!) lets us subtract the
/// cumulative intimacy pause duration strictly from RAGE script timers (`COM_KBOS_NEIGHB`) while
/// leaving all engine clocks, `scrThread::UpdateAll` scheduling, `UIEventBus`, streaming, hair,
/// and DLSS running 100% untouched.
pub const RVA_NATIVE_GET_GAME_TIMER: usize = 0x03E8_5810;
pub const RVA_NATIVE_GET_UNSCALED_TIMER: usize = 0x03E8_57D0;
pub const RVA_NATIVE_GET_FRAME_COUNT: usize = 0x03E8_5700;
pub const ENTRY_NATIVE_SIMPLE_TIMER: &[u8] =
    &[0x56, 0x48, 0x83, 0xEC, 0x20, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xCE];
pub const RVA_NATIVE_GET_GAME_TIMER_SECS: usize = 0x03E8_7170;
pub const ENTRY_NATIVE_GET_GAME_TIMER_SECS: &[u8] =
    &[0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xCE];

/// `audNorthAudioEngine::UnPause()` (`0x140A78620`, verified against 1.0.2.1).
/// Sole caller `0x140A7830D` runs every frame whenever `fwTimer` is unpaused, clearing all gameplay
/// audio timer pause flags (`0x14AA31A80`, `0x14AA31B40`, `0x14AA31B80`, `0x149E585C8`). Detouring
/// this function lets Phase B (animated intimacy scene) keep speech/world audio cleanly paused using
/// Rockstar's exact pause flags + `AudioPauseStreams` (`0x140A78CC0`) without fighting `0x140A7830D`,
/// and automatically resumes all audio on the very first frame after `is_engine_paused()` clears!
/// Exact 16-byte RIP-free prologue (`sub rsp, 0x78; vmovdqa [rsp+0x60], xmm10; vmovdqa [rsp+0x50], xmm9`).
pub const RVA_AUDIO_UNPAUSE: usize = 0x00A7_8620;
pub const ENTRY_AUDIO_UNPAUSE: &[u8] = &[
    0x48, 0x83, 0xEC, 0x78, 0xC5, 0x79, 0x7F, 0x54, 0x24, 0x60, 0xC5, 0x79, 0x7F, 0x4C, 0x24, 0x50,
];
/// `audNorthAudioEngine::PauseStreams(g_AudioEngine)` (`0x140A78CC0`),
/// `audNorthAudioEngine::UnPauseStreams(g_AudioEngine)` (`0x140A788D0`), and `GetAudioEngine()`
/// (`0x144DA4590`), exact helpers called by `audNorthAudioEngine::Pause/UnPause`.
pub const RVA_AUDIO_PAUSE_STREAMS: usize = 0x00A7_8CC0;
pub const RVA_AUDIO_UNPAUSE_STREAMS: usize = 0x00A7_88D0;
pub const ENTRY_AUDIO_PAUSE_STREAMS: &[u8] = &[
    0x56, 0x48, 0x81, 0xEC, 0x50, 0x04, 0x00, 0x00, 0x48, 0x89, 0xCE, 0x48, 0x8D, 0x4C, 0x24, 0x20,
];
pub const RVA_GET_AUDIO_ENGINE: usize = 0x04DA_4590;
pub const ENTRY_GET_AUDIO_ENGINE: &[u8] = &[0xB8, 0x60, 0x16, 0x00, 0x00, 0x48, 0x03, 0x05];

/// `ComputeSpeechTimerId(audSpeechInitParams*) -> u32` (`0x142A9B750`, verified against 1.0.2.1).
/// Sole caller in the entire binary is `inner_sound::BaseInit` (`0x140C25811`), which writes the
/// returned timer ID into `[inner_sound + 0xA84]` -> `audSoundInitParams.TimerId` (`0x142A9BC14`,
/// `0x140F2830C`) -> DSP voice `[voice + 0x44C]`, plus all speech playback clocks/timeouts.
/// Normally returns `0` (shared with ambient world audio). Redirecting `0 -> 6` (`Timer[6]`,
/// already in Rockstar's `g_AudioPauseGroups = [0, 6]`) isolates gameplay speech from ambient
/// sounds so Phase B can pause ONLY `Timer[6]` while ambient world/house audio runs on `Timer[0]`.
/// Exact 12-byte RIP-free prologue (`push rsi; push rdi; sub rsp, 0x28; mov rsi, rcx; mov ecx, [rcx+0x60]`).
pub const RVA_COMPUTE_SPEECH_TIMER_ID: usize = 0x02A9_B750;
pub const ENTRY_COMPUTE_SPEECH_TIMER_ID: &[u8] = &[
    0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x48, 0x89, 0xCE, 0x8B, 0x49, 0x60,
];

/// Rockstar's native UI modal pause-request token API (verified at `0x1428BB4CA` & `0x14289D532`):
/// - `fwTimer::AddPauseRequest(u8 kind=1) -> PauseToken*` (`0x1422269B0`): sets `[0x147446278] |= 1`
///   so ALL 473 engine pause checks (physics, audio, `CAnimScene`, `CConversation`, `scrThread`,
///   `GET_GAME_TIMER`) pause cleanly while Channel 7 `ModalDialogFeed` UI remains 100% interactive.
/// - `fwTimer::RemovePauseRequest(PauseToken** token_ptr)` (`0x1459A31D0`): releases the token and
///   zeroes `*token_ptr`.
pub const RVA_TIMER_ADD_PAUSE_REQ: usize = 0x0222_69B0;
pub const ENTRY_TIMER_ADD_PAUSE_REQ: &[u8] = &[0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x30, 0x89, 0xCB];
pub const RVA_TIMER_REMOVE_PAUSE_REQ: usize = 0x059A_31D0;
pub const ENTRY_TIMER_REMOVE_PAUSE_REQ: &[u8] = &[0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x48, 0x8D, 0x3D];

/// `audNorthAudioEngine` timer group flags & clocks (`0x14AA31A68 + g*0x20`, verified in
/// `audSoundManager::UpdateTimers` `0x14043CD60` & `audNorthAudioEngine::UnPause` `0x140A78620`).
pub const RVA_AUDIO_TIMER_GRP0_SCALE: usize = 0x0AA3_1A78;
pub const RVA_AUDIO_TIMER_GRP0_MS: usize = 0x0AA3_1A7C;
pub const RVA_AUDIO_TIMER_GRP0_PAUSED: usize = 0x0AA3_1A80;
pub const RVA_AUDIO_TIMER_GRP6_SCALE: usize = 0x0AA3_1B38;
pub const RVA_AUDIO_TIMER_GRP6_MS: usize = 0x0AA3_1B3C;
pub const RVA_AUDIO_TIMER_GRP6_PAUSED: usize = 0x0AA3_1B40;
pub const RVA_AUDIO_TIMER_GRP8_PAUSED: usize = 0x0AA3_1B80;
pub const RVA_AUDIO_PAUSED_FLAG: usize = 0x09E5_85C8;

// Native 3D ped speech/VOFX playback & stop pipeline (verified offline against 1.0.2.1):
/// `audSpeechInitParams::ctor(params: *mut u8) -> *mut u8` (`0x1407D1E30`, max touched `+0x1CC`).
pub const RVA_SPEECH_INIT_PARAMS_CTOR: usize = 0x007D_1E30;
pub const ENTRY_SPEECH_INIT_PARAMS_CTOR: &[u8] = &[0x56, 0x57, 0x48, 0x83, 0xEC, 0x38, 0xC5, 0xF8];
/// `audSpeechInitParams::SetSpeechParams(params: *mut u8, preset_hash: u32)` (`0x142A9E610`).
pub const RVA_SPEECH_SET_PARAMS: usize = 0x02A9_E610;
pub const ENTRY_SPEECH_SET_PARAMS: &[u8] = &[0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x85, 0xD2];
/// `audSpeechInitParams` sub-object dtor at `params + 0x120` (`0x1403C9020`).
pub const RVA_SPEECH_INIT_PARAMS_DTOR: usize = 0x003C_9020;
pub const ENTRY_SPEECH_INIT_PARAMS_DTOR: &[u8] = &[0x56, 0x48, 0x83, 0xEC, 0x20, 0x80, 0x79, 0x0F];
/// `rage::sysMemAllocator::Free(ptr: usize)` (`0x144D9C130`, frees `params + 0xD8` when `word[+0xE2] != 0`).
pub const RVA_SYS_MEM_FREE: usize = 0x04D9_C130;
pub const ENTRY_SYS_MEM_FREE: &[u8] = &[0xE9, 0x1B, 0x00, 0x00, 0x00];
/// `PlayPedSpeech(ped: usize, params: *mut u8, out_handle: *mut [u64; 2]) -> i32` (`0x141799F00`).
pub const RVA_PLAY_PED_SPEECH: usize = 0x0179_9F00;
pub const ENTRY_PLAY_PED_SPEECH: &[u8] = &[0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x20, 0x48];
/// `SpeechHandle::ctor(handle: *mut [u64; 2])` (`0x140438820`, zeroes 16 bytes).
pub const RVA_SPEECH_HANDLE_CTOR: usize = 0x0043_8820;
pub const ENTRY_SPEECH_HANDLE_CTOR: &[u8] = &[0x48, 0x89, 0xC8, 0xC5, 0xF8, 0x57, 0xC0, 0xC5];
/// `SpeechHandle::Resolve(handle_lo: u64) -> usize` (`0x1451DC190`, returns live speech ptr or 0).
pub const RVA_SPEECH_HANDLE_RESOLVE: usize = 0x051D_C190;
pub const ENTRY_SPEECH_HANDLE_RESOLVE: &[u8] = &[0x31, 0xC0, 0x48, 0x85, 0xC9, 0x75, 0x01, 0xC3];
/// `StopSpeechHandle(live_speech: usize, delay_ms: u32)` (`0x140D87A10`).
pub const RVA_STOP_SPEECH_HANDLE: usize = 0x00D8_7A10;
pub const ENTRY_STOP_SPEECH_HANDLE: &[u8] = &[0x56, 0x48, 0x83, 0xEC, 0x20, 0x85, 0xD2, 0x74];
/// `StopLiveSpeech(live_speech: usize, reason: u32)` (`0x1409A11B0`, verified against 1.0.2.1).
/// Central transition to `state = 6` (`Stopped`) with `[live + 0x218] = reason`.
/// Exact 12-byte RIP-free prologue (`push r14; push rsi; push rdi; push rbx; sub rsp, 0x28; mov rsi, rcx`).
pub const RVA_STOP_LIVE_SPEECH: usize = 0x009A_11B0;
pub const ENTRY_STOP_LIVE_SPEECH: &[u8] = &[
    0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x28, 0x48, 0x89, 0xCE,
];
/// `SpeechHandle::dtor(handle: *mut [u64; 2])` (`0x14068ADE0`).
pub const RVA_SPEECH_HANDLE_DTOR: usize = 0x0068_ADE0;
pub const ENTRY_SPEECH_HANDLE_DTOR: &[u8] = &[0xE9, 0x0B, 0x00, 0x00, 0x00];
/// `GetSpeechBankId(out_bank_id: *mut u32, voice_hash: *const u32, partial_ctx_hash: *const u32)` (`0x1425ACE60`).
pub const RVA_SPEECH_GET_BANK_ID: usize = 0x025A_CE60;
pub const ENTRY_SPEECH_GET_BANK_ID: &[u8] = &[0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x40, 0x48];
/// `RequestVocalizationBank(slot_ref: *mut BankSlotRef, bank_id: u32, flags_arr: *const BankFlagsArray) -> u32` (`0x14582DFC0`).
/// Reserves/allocates a wave slot handle in `SPEECH_VOCALIZATIONS_BANK_SPECIFIC` / `GENERIC` (`[slot_ref + 0x08]`).
/// MUST be followed by `RVA_SPEECH_LOAD_BANK` (`0x14585F530`) to actually stream the `.awc` bank into RAM!
pub const RVA_SPEECH_REQUEST_BANK: usize = 0x0582_DFC0;
pub const ENTRY_SPEECH_REQUEST_BANK: &[u8] = &[0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54];
/// `LoadVocalizationBank(slot_ref: *mut BankSlotRef)` (`0x14585F530`).
/// Resolves `[slot_ref + 0x08]` via `0x14182A1D0`, checks `slot->GetLoadStatus()` (`vtable + 0x30`:
/// `2 = Loading`, `3 = Loaded`), and calls `slot->LoadBank([slot_ref + 0x10])` (`vtable + 0x28`).
pub const RVA_SPEECH_LOAD_BANK: usize = 0x0585_F530;
pub const ENTRY_SPEECH_LOAD_BANK: &[u8] = &[0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x48, 0x89];
/// `GetWaveSlotByHandle(slot_handle: u32) -> usize` (`0x14182A1D0`, returns `audWaveSlot*` or 0).
pub const RVA_SPEECH_GET_WAVE_SLOT: usize = 0x0182_A1D0;
pub const ENTRY_SPEECH_GET_WAVE_SLOT: &[u8] = &[0x81, 0xF9, 0xFF, 0xFF, 0x01, 0x00, 0x74, 0x43];
/// `ReleaseVocalizationBank(slot_ref: *mut BankSlotRef)` (`0x14068AE90`).
pub const RVA_SPEECH_RELEASE_BANK: usize = 0x0068_AE90;
pub const ENTRY_SPEECH_RELEASE_BANK: &[u8] = &[0x56, 0x48, 0x83, 0xEC, 0x20, 0x8B, 0x41, 0x08];
/// Verified `audWaveSpeechSound` (`SoundType2`, real wave player) & `audDummySpeechSound` (`SoundType3`,
/// silent 3s placeholder) vtable RVAs (`0x140D363FD` & `0x140D3682D`) for live telemetry verification.
pub const RVA_SPEECH_SOUND_VTABLE_WAVE: usize = 0x0631_EFB0;
pub const RVA_SPEECH_SOUND_VTABLE_DUMMY: usize = 0x0631_EE50;

// --- Native Smartphone (`app_contacts` / `app_text_messenger`), UIDataModel & Mission Progression RVAs ---
// Every RVA & prologue byte below is verified directly offline against `game_scarlett_master.exe` (1.0.2.1).
/// `rage::fwuiUIItemCreatorConversion::OnFullRefresh(creator, source_node, target_ui_obj) -> u32` (`0x14100C570`).
/// Exact 15-byte RIP-free prologue (`push r14; push rsi; push rdi; push rbp; push rbx; sub rsp, 0x30; lea r14, [rsp+0x28]`).
pub const RVA_UI_ITEM_CREATOR_FULL_REFRESH: usize = 0x0100_C570;
pub const ENTRY_UI_ITEM_CREATOR_FULL_REFRESH: &[u8] = &[
    0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x30, 0x4C, 0x8D, 0x74, 0x24, 0x28,
];
/// `rage::fwuiUIItemCreatorConversion::OnCollectionChanged(creator, source_node, target_ui_obj, ev) -> u32` (`0x141B0F490`).
/// Exact 14-byte RIP-free prologue (`push r15; push r14; push r12; push rsi; push rdi; push rbp; push rbx; sub rsp, 0x40`).
pub const RVA_UI_ITEM_CREATOR_COLL_CHANGED: usize = 0x01B0_F490;
pub const ENTRY_UI_ITEM_CREATOR_COLL_CHANGED: &[u8] = &[
    0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x40,
];
/// `rage::fwuiObjectDataTemplateConversion::OnFullRefresh(conv, source_node, target_ui_obj) -> u32` (`0x14100CF90`).
/// Exact 19-byte RIP-free prologue (`push r15..rbx; sub rsp, 0x288`).
pub const RVA_UI_OBJ_TEMPLATE_FULL_REFRESH: usize = 0x0100_CF90;
pub const ENTRY_UI_OBJ_TEMPLATE_FULL_REFRESH: &[u8] = &[
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC, 0x88, 0x02, 0x00, 0x00,
];
/// `UIDataModelPath::Canonicalize(path_buf: *mut UiDataModelPathBuf)` (`0x141911CB0`).
/// Called by `fwuiDataBinding::Activate` (`0x14059B7C0`) & `fwuiPathDataContext` (`0x14530EE30`) right before
/// `BuildPropertyPathKey` (`0x1403877D0`) and `LinkProperties` (`0x1414E7580`), so rewriting `UiTextMessengerApp.<prop>`
/// to `[IntimacyMandyRoot, _chat, <prop>]` while Mandy's chatroom is open keeps link AND unlink pairs 100% symmetric.
/// Exact 13-byte RIP-free prologue (`push r14; push rsi; push rdi; push rbp; push rbx; sub rsp, 0x100`).
pub const RVA_UI_DATAMODEL_PATH_CANONICALIZE: usize = 0x0191_1CB0;
pub const ENTRY_UI_DATAMODEL_PATH_CANONICALIZE: &[u8] = &[
    0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC, 0x00, 0x01, 0x00, 0x00,
];
/// `CreateAndInsertUIItem(creator, target_container, item_desc, insert_idx)` (`0x141998390`).
pub const RVA_UI_ITEM_CREATOR_CREATE_ITEM: usize = 0x0199_8390;
pub const ENTRY_UI_ITEM_CREATOR_CREATE_ITEM: &[u8] =
    &[0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x30, 0x41, 0x8A, 0x58, 0x28];
/// `ClearUIItems(creator, target_container)` (`0x14100C610`).
pub const RVA_UI_ITEM_CREATOR_CLEAR_ITEMS: usize = 0x0100_C610;
pub const ENTRY_UI_ITEM_CREATOR_CLEAR_ITEMS: &[u8] = &[0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x50, 0x48];
/// `GetUIContainerInterfaceId(out_hash: *mut u32)` (`0x14066A3D0`).
pub const RVA_UI_GET_CONTAINER_IFACE_ID: usize = 0x0066_A3D0;
pub const ENTRY_UI_GET_CONTAINER_IFACE_ID: &[u8] = &[0x8B, 0x05, 0x12, 0xA7, 0x30, 0x06, 0x89, 0x01, 0xC3];
/// `fwuiPathDataContext` vtable (`0x146318D70`, verified in `0x14100CD02` & `0x14105BC35`).
pub const RVA_UI_PATH_DATA_CONTEXT_VTABLE: usize = 0x0631_8D70;
/// `UIScriptEventMgr::PushEvent(mgr, channel_hash, event_ptr) -> u32` (`0x141B96760`).
/// Exact 19-byte RIP-free prologue.
pub const RVA_UI_SCRIPT_EVENT_PUSH: usize = 0x01B9_6760;
pub const ENTRY_UI_SCRIPT_EVENT_PUSH: &[u8] = &[
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC, 0x78, 0x01, 0x00, 0x00,
];
/// `parStructure::RegisterStatic(static_data, 0) -> parStructure*` (`0x140C884B0`).
pub const RVA_PAR_REGISTER_STATIC: usize = 0x00C8_84B0;
pub const ENTRY_PAR_REGISTER_STATIC: &[u8] = &[0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x89, 0xCB];
/// `CreateParDataModelNode(out_sp16, root_hash_ptr)` (`0x1414E7310`).
pub const RVA_CREATE_PAR_DATAMODEL_NODE: usize = 0x014E_7310;
pub const ENTRY_CREATE_PAR_DATAMODEL_NODE: &[u8] = &[0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x28];
/// `CParDataModelNode::Bind(node_base, cpp_struct, par_struct, 0)` (`0x141B18240`).
pub const RVA_PAR_DATAMODEL_BIND: usize = 0x01B1_8240;
pub const ENTRY_PAR_DATAMODEL_BIND: &[u8] = &[
    0x48, 0x89, 0x91, 0xB8, 0x04, 0x00, 0x00, 0x4C, 0x89, 0x81, 0xC0, 0x04, 0x00, 0x00,
];
/// `UIDataModelMgr::RegisterRoot(ui_mgr, sp16_iface_ptr)` (`0x141B18260`).
pub const RVA_UI_DATAMODEL_REGISTER_ROOT: usize = 0x01B1_8260;
pub const ENTRY_UI_DATAMODEL_REGISTER_ROOT: &[u8] =
    &[0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x50, 0x48, 0x83, 0x3A, 0x00];
/// `UIDataModel::BuildPropertyPathKey(out_pair, path_ptr, path_len)` (`0x1403877D0`).
pub const RVA_UI_DATAMODEL_BUILD_PATH: usize = 0x0038_77D0;
pub const ENTRY_UI_DATAMODEL_BUILD_PATH: &[u8] =
    &[0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x48, 0x89, 0xD7, 0x48, 0x89, 0xCE];
/// `UIDataModelMgr::NotifyPropertyChanged(ui_mgr, pair_ptr)` (`0x140787A70`).
pub const RVA_UI_DATAMODEL_NOTIFY_PROP: usize = 0x0078_7A70;
pub const ENTRY_UI_DATAMODEL_NOTIFY_PROP: &[u8] = &[
    0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x38, 0x80, 0xB9, 0x10, 0x2B, 0x08, 0x00, 0x01,
];
/// `UIDataModel::PushPropertyToTarget(group_count, groups, source_prop, source_pair, target_p0, target_p1)` (`0x14100AE30`).
/// Called from `UIDataModelMgr::NotifyPropertyChangedInternal` (`0x140787B50` -> `0x1422F9BB0`) to invoke
/// `target_prop->CopyFrom(source_prop, 6, &source_pair, &target_pair, 0)` on linked UI widget properties.
/// Exact 13-byte RIP-free prologue (`push rsi; push rdi; push rbx; sub rsp, 0x60; vmovaps [rsp+0x50], xmm6`; within `5..=19` `MAX_DISPLACED`).
pub const RVA_UI_DATAMODEL_PUSH_PROP: usize = 0x0100_AE30;
pub const ENTRY_UI_DATAMODEL_PUSH_PROP: &[u8] = &[
    0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x60, 0xC5, 0xF8, 0x29, 0x74, 0x24, 0x50,
];
/// `CParDataModelProperty` vtable (`0x1461AB1B0`, `GetDataPtr` +0x50 / `GetSize` +0x58 / `GetParType` +0x60 / `GetTypeInfo` +0x68).
pub const RVA_CPAR_DATAMODEL_PROP_VTABLE: usize = 0x061A_B1B0;
/// `atHashStringNamespace::Hash(ns, cstr) -> u32` (`0x144FC2180`).
pub const RVA_HASH32_NS: usize = 0x04FC_2180;
pub const ENTRY_HASH32_NS: &[u8] = &[0x89, 0xC8, 0x48, 0x8B, 0x0D, 0x8F, 0xCB, 0xA3, 0x04];
/// `atHashString64Namespace::Hash(ns, cstr) -> u64` (`0x144F66800`).
pub const RVA_HASH64_NS: usize = 0x04F6_6800;
pub const ENTRY_HASH64_NS: &[u8] = &[0x89, 0xC8, 0x48, 0x8B, 0x0D, 0x27, 0x85, 0xA9, 0x04];
/// `UIAPPS::REQUEST_UIAPP_TRANSITION_BY_HASH(app_hash, trans_hash) -> u8` (`0x1444D0A50`).
pub const RVA_REQUEST_UIAPP_TRANSITION: usize = 0x044D_0A50;
pub const ENTRY_REQUEST_UIAPP_TRANSITION: &[u8] =
    &[0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x40, 0x89, 0xD6, 0x89, 0xCF];
/// `PlaySoundFrontend(sound_hash32, soundset_cstr, arg2=0)` (`0x1443DD870`).
pub const RVA_PLAY_SOUND_FRONTEND: usize = 0x043D_D870;
pub const ENTRY_PLAY_SOUND_FRONTEND: &[u8] = &[0x56, 0x53, 0x48, 0x83, 0xEC, 0x38, 0x89, 0xCE, 0x31, 0xC9];
/// `uiUnlockEvaluatorMission::Evaluate(0, mission_hash) -> u8` (`0x14238E4C0`, vtable `0x1461CC040`,
/// `parStructure` static data `0x146874388`, `CS_JOAAT("uiUnlockEvaluatorMission") = 0xE32D_E0EB`).
/// Ignores `rcx`; builds stat key `{0x88B7A27F, 0, mission_hash}` via `0x1401807D0` and queries
/// `CProgressionMgr` completion bool via `0x14332FAD0`.
pub const RVA_MISSION_UNLOCK_EVAL: usize = 0x0238_E4C0;
pub const ENTRY_MISSION_UNLOCK_EVAL: &[u8] =
    &[0x56, 0x48, 0x83, 0xEC, 0x30, 0x85, 0xD2, 0x74, 0x27, 0x48, 0x8D, 0x74];
/// `GetMissionProgressionMgr() -> CProgressionMgr*` (`0x140203E00`).
pub const RVA_GET_PROGRESSION_MGR: usize = 0x0020_3E00;
pub const ENTRY_GET_PROGRESSION_MGR: &[u8] = &[0x48, 0x83, 0xEC, 0x28, 0x48, 0x8B, 0x0D, 0x8D, 0xF1, 0x71, 0x0A];
pub const RVA_PROGRESSION_ROOT_PTR: usize = 0x0A92_2F98;
pub const RVA_UI_DATAMODEL_MGR_PTR: usize = 0x09E2_4DA8;
pub const RVA_PAR_MANAGER_PTR: usize = 0x0ABC_D240;
pub const RVA_PAR_ATTR_BINDING_RW: usize = 0x0686_4BD0;
pub const RVA_PAR_ATTR_BINDING_RW_VTABLE: usize = 0x061B_5A60;
pub const RVA_UIAPP_MGR_PTR: usize = 0x0999_ABD8;
/// Native `rage::fwuiDynamicList` ABI verified in `game_scarlett_master.exe` (1.0.2.1) & `sixm-client/src/phone_ui.rs`.
pub const RVA_DYNAMIC_LIST_GET_PAR_STRUCT: usize = 0x058B_30C0;
pub const ENTRY_DYNAMIC_LIST_GET_PAR_STRUCT: &[u8] = &[0x56, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x8B, 0x05];
pub const RVA_DYNAMIC_LIST_CTOR: usize = 0x05BD_CD10;
pub const ENTRY_DYNAMIC_LIST_CTOR: &[u8] = &[0x48, 0x89, 0xC8, 0x4C, 0x8D, 0x05, 0xF6, 0x8A];
pub const RVA_DYNAMIC_LIST_VTABLE: usize = 0x0662_5810;
pub const RVA_PURECALL_STUB: usize = 0x05F4_0510;
pub const RVA_DYNAMIC_LIST_RESIZE: usize = 0x05BA_9AB0;
pub const ENTRY_DYNAMIC_LIST_RESIZE: &[u8] = &[0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54];
pub const RVA_DYNAMIC_LIST_SET_ELEMENT: usize = 0x0230_E370;
pub const ENTRY_DYNAMIC_LIST_SET_ELEMENT: &[u8] = &[0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54];
pub const RVA_DYNAMIC_LIST_GET_SLOT: usize = 0x0230_3950;
pub const ENTRY_DYNAMIC_LIST_GET_SLOT: &[u8] = &[0x44, 0x8B, 0x89, 0x28, 0x01, 0x00, 0x00, 0x44];
/// `joaat("com_kbos_neighb")` — Pipework mission hash verified directly in `data.rpf` (`bb07e51b07f62c2d.zmt`).
pub const MISSION_HASH_PIPEWORK: u32 = 0xC851_3199;
pub const CELLPHONE_APP_HASH: u32 = 0xC44A_10D7;

/// Read-only clock globals (`fwTimer::Clock`, verified in `fwTimer::Update` `0x1422264D0`),
/// `CAnimScene` frame mirrors (`0x148002EF4` & `0x1492D7D78`, verified in `0x1416F8140` & `0x145228E90`),
/// `g_AnimScenePool` (`0x14A9ECAC8`, verified in `CAnimSceneManager::Update` `0x14315607D`), and
/// `audSoundManager` pauseable timer groups (`0x14AA31A80` stride `0x20`, group list `0x14764E778`/`0x14764E780`,
/// verified in `audSoundManager::UpdateTimers` `0x14043CD60` & `audNorthAudioEngine::Pause` `0x140A789B0`).
pub const RVA_GAME_CLOCK_MAIN: usize = 0x0ABB_EF40;
pub const RVA_GAME_CLOCK_UNSCALED: usize = 0x0A94_3768;
pub const RVA_SYS_CLOCK_MAIN: usize = 0x0AB5_D010;
pub const RVA_ANIM_SCENE_GAME_FRAME: usize = 0x0800_2EF4;
pub const RVA_ANIM_SCENE_SYS_FRAME: usize = 0x092D_7D78;
pub const RVA_ANIM_SCENE_POOL_PTR: usize = 0x0A9E_CAC8;
pub const RVA_AUDIO_TIMERS_PAUSED_BASE: usize = 0x0AA3_1A80;
pub const RVA_AUDIO_PAUSE_GROUPS_DATA: usize = 0x0764_E778;
pub const RVA_AUDIO_PAUSE_GROUPS_COUNT: usize = 0x0764_E780;

/// `PedCompIsReqMode(ped_comp: usize) -> u8` (`0x140ABF950`, verified inside `RVA_PUT_PIECE` at
/// `0x143850C70`). Returns `1` for player peds (async `req_alloc -> req_submit`) and `0` for
/// NPCs like Mandy (`cs_mandy`, direct NPC path `0x1419E50C0` remove / `0x142797AE0` add).
pub const RVA_PED_COMP_IS_REQ_MODE: usize = 0x00AB_F950;
pub const ENTRY_PED_COMP_IS_REQ_MODE: &[u8] = &[0x48, 0x83, 0xEC, 0x28, 0xE8, 0x47, 0x80, 0xB0, 0xFF];

/// `rage::scrFiberScheduler::DrainPending() -> u8` (`0x141D608B0`, verified against 1.0.2.1).
/// Has 8 callers across pre-/post-physics and worker frame pumps (`0x142BC132C`, `0x143D960FE`,
/// `0x143D96141`, `0x143D9671A`, `0x143DEC125`, `0x145B31B3E`, etc.) that run OUTSIDE
/// `scrThread::UpdateAll`. Skipping and returning `0` (empty queue) while `is_engine_paused()`
/// prevents Pipework's async mission fibers from advancing and teleporting Mandy mid-scene.
/// Exact 12-byte prologue (8 register pushes, zero RIP-rel, stops before `mov eax, 0x3048`).
pub const RVA_SCR_FIBER_DRAIN: usize = 0x01D6_08B0;
pub const ENTRY_SCR_FIBER_DRAIN: &[u8] =
    &[0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53];

/// `rage::scrThread::UpdateAll(u32 insCount)` (`0x143DEC110`) & verified `sm_Threads` offsets
/// (`0x143DEC159..0x143DEC1E7`, `0x1429D5E60`).
/// At `0x143DEC1E0`: `cmp dword ptr [rdi + 0x34C], 0x64; je skip` pauses a single thread cleanly
/// without killing it or resetting its state; `[rdi + 0x39E] == 1` identifies pauseable mission/story
/// scripts (leaving system/HUD/UI/streaming threads completely untouched).
pub const RVA_SCR_UPDATE_ALL: usize = 0x03DE_C110;
pub const ENTRY_SCR_UPDATE_ALL: &[u8] = &[
    0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x81, 0xEC, 0xA0, 0x00, 0x00, 0x00,
];
pub const RVA_SCR_THREADS_DATA: usize = 0x09DF_7858;
pub const RVA_SCR_THREADS_COUNT: usize = 0x09DF_7860;
pub const SCR_THREAD_HASH_OFF: usize = 0x2B0;
pub const SCR_THREAD_STATE_OFF: usize = 0x344;
pub const SCR_THREAD_ID_OFF: usize = 0x348;
pub const SCR_THREAD_PAUSE_OFF: usize = 0x34C;
pub const SCR_THREAD_CAN_PAUSE_OFF: usize = 0x39E;

// --- Verified game functions called directly (prologue checked before calling) ---
pub const RVA_GET_ENTITY_SKELETON: usize = 0x04E2_58A0;
pub const ENTRY_GET_ENTITY_SKELETON: &[u8] = &[0x56, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x89, 0xCE, 0xE8, 0x43, 0x00, 0x00];

pub const RVA_GET_BONE_IDX_FROM_TAG: usize = 0x0007_46E0;
pub const ENTRY_GET_BONE_IDX_FROM_TAG: &[u8] =
    &[0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53];

pub const RVA_GET_ENTITY_BONE_POS: usize = 0x00AA_A700;
pub const ENTRY_GET_ENTITY_BONE_POS: &[u8] =
    &[0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x58, 0x4C, 0x89, 0xC6];

pub const RVA_PUT_PIECE: usize = 0x0385_0C10;
pub const ENTRY_PUT_PIECE: &[u8] = &[0x41, 0x57, 0x41, 0x56, 0x56];

pub const RVA_ITEM_DEF: usize = 0x0006_5FB0;
pub const ENTRY_ITEM_DEF: &[u8] = &[0x0F, 0xB6, 0xC1, 0x48, 0x8D, 0x0C, 0x40, 0xC1, 0xE1, 0x04, 0x48, 0x03];

pub const RVA_LOCK: usize = 0x0000_4B40;
pub const RVA_UNLOCK: usize = 0x04D9_DAB0;
pub const ENTRY_UNLOCK: &[u8] = &[0x48, 0x8B, 0x01, 0xFF, 0x49, 0x10];
pub const RVA_NATIVES_LOCK: usize = 0x0AAD_44E0;

// Streaming look preloader (verified in `swap/wears.rs` for 1.0.2.1)
pub const RVA_DEFAULT_LOOK: usize = 0x05B5_6080;
pub const ENTRY_DEFAULT_LOOK: &[u8] = &[0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x28];
pub const RVA_LOAD_LOOK: usize = 0x05BA_FA20;
pub const ENTRY_LOAD_LOOK: &[u8] = &[0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x70];

// Script-thread entity control & native feed toast functions (verified by disassembly of 1.0.2.1)
/// `EntityPtrToRef16(entity: *mut u8, out_ref: *mut [u64; 2], mode: u32)` (`0x1402A6520`, mode=2).
pub const RVA_ENTITY_TO_REF16: usize = 0x002A_6520;
pub const ENTRY_ENTITY_TO_REF16: &[u8] = &[0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x38];

/// `FREEZE_ENTITY_POSITION` inner (`0x143C32630`, called under `RVA_NATIVES_LOCK`).
pub const RVA_FREEZE_ENTITY: usize = 0x03C3_2630;
pub const ENTRY_FREEZE_ENTITY: &[u8] = &[0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x30];

/// `SET_ENTITY_COLLISION` direct `CEntity*` inner (`0x1420833E0`).
pub const RVA_SET_ENTITY_COLLISION: usize = 0x0208_33E0;
pub const ENTRY_SET_ENTITY_COLLISION: &[u8] = &[0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x28];

/// GTA 6 native synchronous physics `WorldProbe` raycast primitives (verified by disassembly of
/// `0x144B9C030` and `0x140FDBA70` in `game_scarlett_master.exe` 1.0.2.1):
/// - `CShapeTestProbeDesc::Ctor` (`0x1451AE520`): initializes 0x500-byte probe descriptor on stack.
/// - `CShapeTestProbeDesc::GetProbe` (`0x144FEBB80`): returns `desc + 0x4A0` inner probe pointer.
/// - `SetStartAndEnd` (`0x1451AE4B0`): sets 16-byte aligned start/end `Vec4` endpoints.
/// - `SetResultsStructure` (`0x144F65500`): attaches `phIntersection` hit buffer (`0x30` bytes/hit).
/// - `SubmitSyncProbe` (`0x14141ABE0` -> `0x140411760`): runs synchronous raycast against `PHLEVEL`,
///   writing hit world position `(x, y, z)` at `[hit + 0x00..0x0C]` and returning hit count.
pub const RVA_WORLD_PROBE_CTOR: usize = 0x051A_E520;
pub const ENTRY_WORLD_PROBE_CTOR: &[u8] = &[0x56, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x89, 0xCE];
pub const RVA_WORLD_PROBE_GET: usize = 0x04FE_BB80;
pub const ENTRY_WORLD_PROBE_GET: &[u8] = &[0x48, 0x8D, 0x81, 0xA0, 0x04, 0x00, 0x00, 0xC3];
pub const RVA_WORLD_PROBE_SET_SE: usize = 0x051A_E4B0;
pub const ENTRY_WORLD_PROBE_SET_SE: &[u8] = &[0xC4, 0xC1, 0x78, 0x28, 0x00, 0xC5, 0xF8, 0x28];
pub const RVA_WORLD_PROBE_SET_RES: usize = 0x04F6_5500;
pub const ENTRY_WORLD_PROBE_SET_RES: &[u8] = &[0x41, 0x81, 0xF8, 0xFE, 0xFF, 0x00, 0x00, 0xB8];
pub const RVA_WORLD_PROBE_SUBMIT: usize = 0x0141_ABE0;
pub const ENTRY_WORLD_PROBE_SUBMIT: &[u8] = &[0x48, 0x89, 0x91, 0x70, 0x04, 0x00, 0x00, 0x4C];
/// Verified RAGE 9 `WorldProbe` include flags:
/// - `0x4` (`FindGroundZ` `0x140FDBC34`): static world/map/interior geometry (floors, walls, stairs).
/// - `0x2084` (`0x143468401`): map + objects/furniture/cover (floors, walls, beds, couches, tables).
pub const WORLD_PROBE_FLAGS_MAP: u64 = 0x0004;
pub const WORLD_PROBE_FLAGS_MAP_AND_PROPS: u64 = 0x2084;
pub const WORLD_PROBE_TYPE_FLAGS: u64 = 0x0040_0000;

/// Verified `CInteriorProxy` & `CDoorSystemData` globals and helpers (`game_scarlett_master.exe` 1.0.2.1):
/// - `RVA_INTERIOR_PROXY_POOL` (`0x09E5_76C8`): `fwPool<CInteriorProxy>` (`+0x00` arch_key, `+0x30` bboxMin, `+0x40` bboxMax)
/// - `RVA_DOOR_SYSTEM_POOL` (`0x07C2_2DF0`): `fwPool<CDoorSystemData>` (`+0x2C` entity_id, `+0x34` flags)
/// - `GetInteriorAtCoords` (`0x0196_E550`) & `GetDoorEntity` (`0x054A_A3E0`).
pub const RVA_INTERIOR_PROXY_POOL: usize = 0x09E5_76C8;
pub const RVA_DOOR_SYSTEM_POOL: usize = 0x07C2_2DF0;
pub const RVA_GET_INTERIOR_AT_COORDS: usize = 0x0196_E550;
pub const ENTRY_GET_INTERIOR_AT_COORDS: &[u8] =
    &[0x48, 0x83, 0xEC, 0x38, 0xC5, 0xF8, 0x28, 0x01, 0x48, 0x8D];
pub const RVA_GET_DOOR_ENTITY: usize = 0x054A_A3E0;
pub const ENTRY_GET_DOOR_ENTITY: &[u8] =
    &[0x81, 0xF9, 0xFF, 0xFF, 0x01, 0x00, 0x74, 0x4D, 0x48, 0x8B];
const PROXY_ARCH_KEY_OFF: usize = 0x00;
const PROXY_BBOX_MIN_OFF: usize = 0x30;
const PROXY_BBOX_MAX_OFF: usize = 0x40;
const DOOR_ENTITY_ID_OFF: usize = 0x2C;
const DOOR_FLAGS_OFF: usize = 0x34;
const DOOR_LOCK_MASK: u32 = 0x01B8_0441;

/// `CEntity::SetIsVisibleForModule(ent, module_bit, visible, update_attached)` (`0x140B19CC0`,
/// verified against 1.0.2.1). Clears/sets `1 << module_bit` in the entity's 32-bit visibility
/// extension, updates `[ent + 0x34]` bit 0 (`IS_VISIBLE`), immediately updates `CObject` drawables
/// (`0x1409AD580`) & render-thread visibility (`0x1402E5B80`), and when `update_attached = 1`
/// propagates cleanly to attached children (e.g. the cigar box's hinged lid).
pub const RVA_SET_ENTITY_VISIBLE_MODULE: usize = 0x00B1_9CC0;
pub const ENTRY_SET_ENTITY_VISIBLE_MODULE: &[u8] =
    &[0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x50, 0x45, 0x89];

/// `SET_ENTITY_COORDS` inner (`0x141B74350`, heading in radians, called under `RVA_NATIVES_LOCK`).
pub const RVA_SET_ENTITY_COORDS: usize = 0x01B7_4350;
pub const ENTRY_SET_ENTITY_COORDS: &[u8] = &[0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC, 0x98, 0x00, 0x00, 0x00];

/// Legacy `RVA_CLEAR_PED_TASKS_IMM` (`0x144AA4B50`, retained unchanged for existing callers).
pub const RVA_CLEAR_PED_TASKS_IMM: usize = 0x04AA_4B50;
pub const ENTRY_CLEAR_PED_TASKS_IMM: &[u8] = &[0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x40];

/// Real `TASK::CLEAR_PED_TASKS` inner (`0x1444F75D0`, wrapper `0x1444BD4D0`, takes `CPed*` directly):
/// calls `0x145C79E80(ped, 0, 1)` (`CPedIntelligence` task-tree clear) + `0x141C97AE0(eventGroup, -1)`.
pub const RVA_CLEAR_PED_TASKS: usize = 0x044F_75D0;
pub const ENTRY_CLEAR_PED_TASKS: &[u8] =
    &[0x56, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x85, 0xC9, 0x74, 0x3E, 0x48, 0x89];

/// Real `TASK::CLEAR_PED_TASKS_IMMEDIATELY` inner (`0x141C97670`, wrapper `0x1444BD5C0`):
/// `(ped_ref16: *const EntityRef16, keep_secondary: u8, force_idle_motion: u8)`
/// resolves `CPed*` (`0x14526E340`), zeroes physics velocity, invokes `CPed::ClearTasksImmediately`
/// (`0x141C97B40`), and when `force_idle_motion == 1` forces `MOTIONSTATE_IDLE` (`0x9072A713`).
pub const RVA_CLEAR_PED_TASKS_IMM_REAL: usize = 0x01C9_7670;
pub const ENTRY_CLEAR_PED_TASKS_IMM_REAL: &[u8] =
    &[0x56, 0x53, 0x48, 0x83, 0xEC, 0x38, 0x48, 0x8B, 0x01, 0x48, 0x8B, 0x49];

/// Real `TASK::STOP_ANIM_TASK` inner (`0x1444EC5A0`, wrapper `0x1444C41A0`):
/// `(entity_ref16: *const EntityRef16, dict_hash: u32, clip_hash: u32, blend_out_delta: f32)`
/// finds the active `CTaskScriptedAnimation` matching `(dict_hash, clip_hash)` and blends it out cleanly.
pub const RVA_STOP_ANIM_TASK: usize = 0x044E_C5A0;
pub const ENTRY_STOP_ANIM_TASK: &[u8] =
    &[0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x60];

/// GTA 6 native Type 1 Feed Toast (`0x14225C6F0`, guard `0x1474F6B00`, feed ptr `0x1478AEF28`).
pub const RVA_FEED_POST_TYPE1: usize = 0x0225_C6F0;
pub const ENTRY_FEED_POST_TYPE1: &[u8] = &[0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x20];
pub const RVA_FEED_GUARD: usize = 0x074F_6B00;
pub const RVA_FEED_OBJ_PTR: usize = 0x078A_EF28;

/// GTA 6 native Modal Choice Dialog (`FeedsRoot.ModalDialogFeed`, Channel 7) verified against 1.0.2.1:
/// - `ModalItemCtor(item_0xf8)` (`0x14237F610`): initializes the 0xF8-byte `ModalDialogItem` & 8 button slots.
/// - `PostModalDialog(feed_mgr, item_0xf8) -> u32 handle` (`0x14225CCB0`): posts Channel 7 modal dialog.
/// - `DismissFeedItem(feed_mgr, channel=7, handle)` (`0x14225D290`): dismisses the modal cleanly by handle.
/// - `UIEventBus::Dispatch(bus, uiEvent*)` (`0x14224CD60`): delivers `UI_EVENT_CHANNEL_FEED` (`channel == 0`)
///   button presses (`FeedAccept`, `FeedOption`, `FeedBack`, `FeedOptionAlt`) from keyboard/mouse & controller.
pub const RVA_MODAL_ITEM_CTOR: usize = 0x0237_F610;
pub const ENTRY_MODAL_ITEM_CTOR: &[u8] =
    &[0x56, 0x48, 0x83, 0xEC, 0x20, 0xBA, 0x07, 0x00, 0x00, 0x00, 0x48, 0x89, 0xCE];
pub const RVA_FEED_POST_MODAL: usize = 0x0225_CCB0;
pub const ENTRY_FEED_POST_MODAL: &[u8] =
    &[0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x89, 0xCE, 0xB9, 0xF8, 0x00, 0x00, 0x00];
pub const RVA_FEED_DISMISS: usize = 0x0225_D290;
pub const ENTRY_FEED_DISMISS: &[u8] =
    &[0x48, 0x83, 0xEC, 0x38, 0x48, 0x8D, 0x44, 0x24, 0x20, 0x48, 0x81, 0xC1, 0x18, 0x14, 0x00, 0x00];
pub const RVA_UI_EVENT_BUS_DISPATCH: usize = 0x0224_CD60;
pub const ENTRY_UI_EVENT_BUS_DISPATCH: &[u8] =
    &[0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x58, 0x48, 0x89, 0xD6, 0x48, 0x89, 0xCB];

// --- Verified Milestone 3: 2-Stage Ped Model Streaming, World-Space Ped Spawning, AI Tasks, Blips & GPS ---
/// `rage::sysMemAllocator::Allocate` (`0x144F97130`, live-verified in `mod-burglary`).
pub const RVA_GAME_ALLOC: usize = 0x04F9_7130;
pub const ENTRY_GAME_ALLOC: &[u8] = &[0xBA, 0x10, 0x00, 0x00, 0x00, 0xE9, 0x36, 0x50, 0xE0, 0xFF];

/// 2-stage TLS-free model streaming pipeline (live-verified in `mod-burglary/src/rva.rs`):
/// Stage 1: `CModelRequest::Request` (`0x016F_74F0`) / `HasLoaded` (`0x0207_8B00`) / `Release` (`0x0161_1D80`).
/// Stage 2: `strModelRequest::Request` (`0x007A_0F90`, flags=`0x16`) / `IsRequested` (`0x0530_80E0`) /
///          `Release` (`0x052D_56F0`), plus `CModelInfo::HasLoaded(model_idx)` (`0x04F1_6110`, works directly for peds `type==5`).
pub const RVA_MODEL_REQ_REQUEST: usize = 0x016F_74F0;
pub const ENTRY_MODEL_REQ_REQUEST: &[u8] = &[0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x60, 0x48, 0x89, 0xD3];
pub const RVA_MODEL_REQ_HAS_LOADED: usize = 0x0207_8B00;
pub const ENTRY_MODEL_REQ_HAS_LOADED: &[u8] = &[0x0F, 0xB6, 0x41, 0x14, 0x83, 0xF8, 0x01, 0x75, 0x09, 0x48];
pub const RVA_MODEL_REQ_RELEASE: usize = 0x0161_1D80;
pub const ENTRY_MODEL_REQ_RELEASE: &[u8] = &[0x56, 0x48, 0x83, 0xEC, 0x20, 0x0F, 0xB6, 0x41, 0x14, 0x83];
pub const RVA_STR_REQ_MODEL: usize = 0x007A_0F90;
pub const ENTRY_STR_REQ_MODEL: &[u8] = &[0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57];
pub const RVA_STR_REQ_HAS_LOADED: usize = 0x0530_80E0;
pub const ENTRY_STR_REQ_HAS_LOADED: &[u8] = &[0x0F, 0xB7, 0x01, 0xA9, 0xFF, 0x3F, 0x00, 0x00, 0x0F, 0x85];
pub const RVA_STR_REQ_RELEASE: usize = 0x052D_56F0;
pub const ENTRY_STR_REQ_RELEASE: &[u8] = &[0x56, 0x48, 0x83, 0xEC, 0x20, 0x0F, 0xB7, 0x01, 0xA9, 0xFF];
pub const RVA_MODEL_HAS_LOADED: usize = 0x04F1_6110;
pub const ENTRY_MODEL_HAS_LOADED: &[u8] = &[0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54];
pub const RVA_STR_REQ_TAG: usize = 0x0AAE_B6EC;

/// `CPedFactory::CreatePedDirect` (`0x143B6A750`) look-resolution & look-loaded helpers:
/// - `GetModelLookEntry(model_idx, look_idx) -> *const LookEntry` (`0x145B56120` -> `0x141D6FCE0`):
///   returns the `0x20`-byte look entry `{ +0x00: u32 look_id, +0x04: u32 outfit_store_id, ... }`, or NULL past end.
/// - `HasLookLoaded(model_idx, look12, flags) -> u8` (`0x14032AC60`): returns 1 once the look's clothing/body pack is resident.
/// - `MANDY_PIPEWORK_OUTFIT_ID` (`0x181B_1544`): Mandy's authentic Pipework Character (bikini top `0x662D_9BF7`,
///   g-string `0x191C_995C`, flip-flops `0x9690_A6D0`, necklace `0xBCB9_EEF9`, plus Pipework hair/head/body).
pub const RVA_GET_MODEL_LOOK_ENTRY: usize = 0x05B5_6120;
pub const ENTRY_GET_MODEL_LOOK_ENTRY: &[u8] =
    &[0x56, 0x48, 0x83, 0xEC, 0x20, 0x89, 0xD6, 0xE8, 0xA4, 0xC8, 0x33, 0xFF];
pub const RVA_HAS_LOOK_LOADED: usize = 0x0032_AC60;
pub const ENTRY_HAS_LOOK_LOADED: &[u8] =
    &[0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x38, 0x89, 0xC8, 0xF7];
pub const MANDY_PIPEWORK_OUTFIT_ID: u32 = 0x181B_1544;

/// Native GTA 6 `CEntityPromptNameComponent` (ECS slot `0x6a`, pool `0x1499AB020`, manager `0x14993C290`):
/// read directly by `GetPedPromptDisplayName` (`0x142FF4F50` -> `0x1430454B0` -> `dword [comp + 0x20]`)
/// and formatted through `CTheText` (`0x1436FA1C5` -> `0x1422DB5B0` -> `0x141816DD0`) so locking onto
/// Mandy displays `"MANDY"` (`0x2CF6_1041`) instead of ambient `"LOCAL"`.
pub const RVA_GET_ENTITY_PROMPT_NAME_COMP: usize = 0x0275_1110;
pub const ENTRY_GET_ENTITY_PROMPT_NAME_COMP: &[u8] =
    &[0xB8, 0x11, 0x05, 0x00, 0x00, 0x48, 0x8D, 0x15, 0x94, 0xE2, 0x46, 0x08];
pub const RVA_ADD_ENTITY_PROMPT_NAME_COMP: usize = 0x01A5_CAE0;
pub const ENTRY_ADD_ENTITY_PROMPT_NAME_COMP: &[u8] =
    &[0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x20, 0xB8];
pub const RVA_ENTITY_PROMPT_NAME_MGR: usize = 0x0993_C290;
pub const RVA_ENTITY_PROMPT_NAME_POOL: usize = 0x099A_B020;
/// Verified stock `CTheText` label hash for `"Mandy"` (proven live in Contacts & WhatUp! chat header).
pub const MANDY_PROMPT_NAME_HASH: u32 = 0x2CF6_1041;

/// 100% TLS-free world-space ped creation & cleanup (verified at `0x144BEFC20`, `0x144C0CC00`, `0x143B6A750`, `0x1409EA7E0`).
/// When `byte [params + 8] == 0x22`, `CPedFactory::CreatePedDirect` (`0x143B6A750`) automatically resolves
/// and applies the ped's stock default outfit (`0x14075F0E0` + `0x14032AC60` + `0x145BAFA20`), constructs `CPed`,
/// and adds it to `CGameWorld` (`0x141081000`).
pub const RVA_PED_CREATE_PARAMS_INIT: usize = 0x009A_C2E0;
pub const ENTRY_PED_CREATE_PARAMS_INIT: &[u8] = &[0x56, 0x57, 0x48, 0x83, 0xEC, 0x38, 0xC5, 0xF8, 0x29, 0x74];
pub const RVA_PED_CREATE_DIRECT: usize = 0x03B6_A750;
pub const ENTRY_PED_CREATE_DIRECT: &[u8] = &[0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x30, 0x80, 0x79, 0x08];
pub const RVA_PED_POST_SPAWN_INIT: usize = 0x0128_AC60;
pub const ENTRY_PED_POST_SPAWN_INIT: &[u8] = &[0x56, 0x53, 0x48, 0x83, 0xEC, 0x58, 0x44, 0x89, 0xC3, 0x41];
/// Universal lock-free, double-delete-safe `CEntity::QueueDestroy(CEntity*) -> u8` (`0x1409EA7E0`,
/// reads `[entity + 0x30]` entity kind so it works on `CPed`, `CVehicle`, and `CObject`).
/// Exact 8-byte RIP-free instruction-boundary prologue (`push rsi; sub rsp, 0x20; mov rsi, rcx`).
pub const RVA_QUEUE_DESTROY_ENTITY: usize = 0x009E_A7E0;
pub const ENTRY_QUEUE_DESTROY_ENTITY: &[u8] = &[0x56, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x89, 0xCE];
/// Direct `CPed::Destroy(CPed* ped, u8 arg2) -> u8` (`0x14124D700`, single funnel for ALL 10 ped
/// destruction sites including `QueueDestroy` drain `0x14138BBC5` AND population/area cleanup
/// `0x141AA60E0` which bypasses `CEntity::QueueDestroy` for `kind == 3` peds!).
/// Exact 8-byte RIP-free instruction-boundary prologue (`push rsi; sub rsp, 0x20; mov rsi, rcx`).
pub const RVA_DESTROY_PED: usize = 0x0124_D700;
pub const ENTRY_DESTROY_PED: &[u8] = &[0x56, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x89, 0xCE];
/// Direct `CVehicle::Destroy(CVehicle* veh, u8 arg2) -> u8` (`0x142363D20`, all 8 direct vehicle
/// destruction sites including `QueueDestroy` drain `0x14138BC1D`).
/// Exact 10-byte RIP-free instruction-boundary prologue (`push r15; push r14; push r12; push rsi; push rdi; push rbp; push rbx`).
pub const RVA_DESTROY_VEHICLE: usize = 0x0236_3D20;
pub const ENTRY_DESTROY_VEHICLE: &[u8] = &[0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53];
/// Population/scenario ped-deletion gate `CanPedBeDeleted(CPed*, u8 allow_flag) -> u8` (`0x1450C1070`,
/// 8 callers across `CPedPopulation` and scenario cleanup at `0x144A7xxxx`).
/// Exact 7-byte RIP-free instruction-boundary prologue (`push rsi; push rdi; push rbx; sub rsp, 0x20`).
pub const RVA_CAN_PED_BE_DELETED: usize = 0x050C_1070;
pub const ENTRY_CAN_PED_BE_DELETED: &[u8] = &[0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x20];

/// Read-only ped state queries (100% TLS-free):
/// - `IsPedDeadOrDying(ped_ref: u32) -> u8` (`0x144E23920`: checks `death_state in {5, 6}`).
/// - `GetPedVehicle(ped_ref: u32) -> CVehicle*` (`0x144EB3750` -> `0x144EB3780` -> `0x144EB37F0`).
pub const RVA_IS_PED_DEAD_OR_DYING: usize = 0x04E2_3920;
pub const ENTRY_IS_PED_DEAD_OR_DYING: &[u8] = &[0x48, 0x83, 0xEC, 0x28, 0xE8, 0x17, 0x00, 0x00, 0x00, 0x83];
pub const RVA_GET_PED_VEHICLE: usize = 0x04DD_7510;
pub const ENTRY_GET_PED_VEHICLE: &[u8] = &[
    0x48, 0x83, 0xEC, 0x28, 0xE8, 0x27, 0x00, 0x00, 0x00, 0x48, 0x85, 0xC0, 0x74, 0x0F, 0xF6, 0x40,
];

/// Verified native GTA 6 `CPedGroup` / `CPedGroups` companion follower implementations (called under `RVA_NATIVES_LOCK`):
/// - `PED::GET_PED_GROUP_INDEX` (`0x145E8F3B0`, wrapper `0x144BCC890`, hash `0x4B18598A0E9D1ECC`):
///   `(out_group_id: *mut GroupId16, ped: *const CPed)` — returns the ped's 16-byte `GroupId16` (for Jason,
///   converts his permanent `PLAYER_GROUP` index `[group + 0x12E0]` when `[group + 0x1260] == 6`).
/// - `PED::SET_GROUP_SEPARATION_RANGE` (`0x144BE2E40`, wrapper `0x144BD70A0`, hash `0x73011B1BBEFD387A`):
///   `(group_id: *const GroupId16, range: f32)` — writes `CPedGroup + 0x101C` (`m_fMaxSeparation`) via `0x141AE8850`.
/// - `PED::SET_GROUP_FORMATION` (`0x144BE2E90`, wrapper `0x144BD7040`, hash `0x508173E131D0A03C`):
///   `(group_id: *const GroupId16, formation_type: i32)` — maps enum via `0x14413BA80` -> `0x14127F310` (`0` = default).
/// - `PED::SET_PED_AS_GROUP_MEMBER` (`0x144BE21E0`, wrapper `0x144BD7B80`, hash `0x9A24CE4A60CB7F01`):
///   `(ped_ref: *const EntityRef16, group_id: *const GroupId16)` — checks `IsWithinSeparationRange` (`0x144151920`),
///   calls `CPedGroupMembership::AddFollower` (`0x141817240`), updates `CPedGroup::Process` (`0x140E6D980`),
///   and links follower into native `CPedGroupIntelligence` (`0x140F94B30` -> `CTaskFollowLeaderInFormation` + vehicle sync).
/// - `PED::SET_PED_NEVER_LEAVES_GROUP` (`0x144BE1A70`, wrapper `0x144BD8430`, hash `0x4C0DB9B8D1D0BDBF`):
///   `(ped_ref: *const EntityRef16, group_id: *const GroupId16, toggle: u8)` — sets bit `0x1C` of `[ped_config_flags + 0xE40]`.
/// - `PED::IS_PED_IN_GROUP_OF` (`0x144BE7A90`, wrapper `0x144BD0840`, hash `0xCB98EE6E644FE1C7`):
///   `(ped: *const CPed, group_id: *const GroupId16, check_leader: u8) -> u8` — checks group membership.
/// - `PED::REMOVE_PED_FROM_GROUP` (`0x144BE5690`, wrapper `0x144BD43F0`, hash `0x04EB943D128BFF80`):
///   `(ped_ref: *const EntityRef16)` — removes non-player ped from `CPedGroupMembership` (`0x140997760`),
///   updates `CPedGroup::Process` (`0x140E6D980`), and unlinks from group intelligence (`0x1404DFA50`).
pub const RVA_GET_PED_GROUP_INDEX: usize = 0x05E8_F3B0;
pub const ENTRY_GET_PED_GROUP_INDEX: &[u8] = &[0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x40, 0xC5];
pub const RVA_SET_GROUP_SEPARATION_RANGE: usize = 0x04BE_2E40;
pub const ENTRY_SET_GROUP_SEPARATION_RANGE: &[u8] = &[0x48, 0x83, 0xEC, 0x48, 0xC5, 0xF8, 0x29, 0x74];
pub const RVA_SET_GROUP_FORMATION: usize = 0x04BE_2E90;
pub const ENTRY_SET_GROUP_FORMATION: &[u8] = &[0x56, 0x57, 0x48, 0x83, 0xEC, 0x38, 0xC5, 0xF8];
pub const RVA_SET_PED_AS_GROUP_MEMBER: usize = 0x04BE_21E0;
pub const ENTRY_SET_PED_AS_GROUP_MEMBER: &[u8] = &[0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x55, 0x53];
pub const RVA_SET_PED_NEVER_LEAVES_GROUP: usize = 0x04BE_1A70;
pub const ENTRY_SET_PED_NEVER_LEAVES_GROUP: &[u8] = &[0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC];
pub const RVA_IS_PED_IN_GROUP_OF: usize = 0x04BE_7A90;
pub const ENTRY_IS_PED_IN_GROUP_OF: &[u8] = &[0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x38];
pub const RVA_REMOVE_PED_FROM_GROUP: usize = 0x04BE_5690;
pub const ENTRY_REMOVE_PED_FROM_GROUP: &[u8] = &[0x56, 0x57, 0x48, 0x83, 0xEC, 0x38, 0x48, 0x8B];

/// Verified native GTA 6 companion relationship & non-temporary event blocking RVAs (1.0.2.1):
/// - `REL_PLAYER_ALLY_HASH = 0xA448_EF1C` (`joaat("REL_PLAYER_ALLY")`, `.rdata 0x1465B0328`):
///   used by GTA 6's own `CPedGroup` companion recruitment (`0x1439A702C..0x1439A704E`) and
///   friendly-target checks (`0x1427FC97A`).
/// - `RVA_SET_PED_REL_GROUP_HASH` (`0x141742AA0`): `fn(ped: CPed*, hash: *const u32, set_default: u8)` —
///   resolves `CRelationshipGroup*` (`0x140113960`), sets both current (`+0x50`) and default (`+0x40`)
///   relationship groups via `0x1420861B0`, and updates the relationship registry (`0x143C60840`).
/// - `RVA_GET_REL_GROUP` (`0x144FC0450`): `fn(ped: CPed*) -> *const CRelationshipGroup` (`+0x10 = u32 hash`).
/// - `RVA_SET_PED_CONFIG_FLAG` (`0x141267370`): `fn(ped: CPed*, flag: u32, enable: u8)` — used with
///   `PED_CONFIG_FLAG_PLAYER_ALLY_COMPANION = 222` (`orb $0x40, [flags+0x2B]` at `0x1439A704E`).
/// - `RVA_GET_PED_INTEL_EVENTS` (`0x144D9F7C0`) + `RVA_CLEAR_PED_NON_TEMP_EVENTS` (`0x1409C4A90`) +
///   `RVA_GET_PED_EVENT_BLOCKING_COMP` (`0x144EDA820`) + `RVA_SET_PED_EVENT_BLOCKING` (`0x140439150`):
///   verified directly from `PED::SET_BLOCKING_OF_NON_TEMPORARY_EVENTS` (`0x144BDFF80`, hash `0x1F04AC9828A5330A`).
///   Calling slot `source = 1` with `duration_sec = -1.0` sets infinite expiry (`0xFFFF_FFFF`) into
///   `[comp + 0x78]` and `[comp + 0xC8]` with zero script-thread lifetime dependency, stopping ambient
///   flee/panic/911-phone witness reactions while preserving `CPedGroup` follow & vehicle-boarding AI.
pub const REL_PLAYER_ALLY_HASH: u32 = 0xA448_EF1C;
pub const PED_CONFIG_FLAG_PLAYER_ALLY_COMPANION: u32 = 222;
pub const RVA_SET_PED_REL_GROUP_HASH: usize = 0x0174_2AA0;
pub const ENTRY_SET_PED_REL_GROUP_HASH: &[u8] = &[0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x20, 0x48];
pub const RVA_GET_REL_GROUP: usize = 0x04FC_0450;
pub const ENTRY_GET_REL_GROUP: &[u8] = &[0x56, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x89, 0xCE];
pub const RVA_SET_PED_CONFIG_FLAG: usize = 0x0126_7370;
pub const ENTRY_SET_PED_CONFIG_FLAG: &[u8] = &[0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x28];
pub const RVA_GET_PED_INTEL_EVENTS: usize = 0x04D9_F7C0;
pub const ENTRY_GET_PED_INTEL_EVENTS: &[u8] = &[0x89, 0xC8, 0x25, 0x00, 0x00, 0x3E, 0x00, 0x3D];
pub const RVA_CLEAR_PED_NON_TEMP_EVENTS: usize = 0x009C_4A90;
pub const ENTRY_CLEAR_PED_NON_TEMP_EVENTS: &[u8] = &[0x45, 0x89, 0xC1, 0x41, 0x89, 0xD0, 0x31, 0xD2];
pub const RVA_GET_PED_EVENT_BLOCKING_COMP: usize = 0x04ED_A820;
pub const ENTRY_GET_PED_EVENT_BLOCKING_COMP: &[u8] = &[0x89, 0xC8, 0x25, 0x00, 0x00, 0x3E, 0x00, 0x3D];
pub const RVA_SET_PED_EVENT_BLOCKING: usize = 0x0043_9150;
pub const ENTRY_SET_PED_EVENT_BLOCKING: &[u8] = &[0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57];

/// Verified native GTA 6 `TASK_*` script-thread implementations (called under `RVA_NATIVES_LOCK`):
/// - `TASK_FOLLOW_NAV_MESH_TO_COORD` (`0x1444E80A0`, wrapper `0x1444C5780`, hash `0xB18F2271E4EB8ABE`, `tid=0x41`):
///   full RAGE navmesh pathfinder (`CTaskComplexControlMovement` `0x108` + `0x1434F0A30`, `m_fWarpTimer = timeout * 0.001`,
///   so `-1` disables warping) — walks cleanly around walls, furniture, doors, and down stairs on dismissal.
/// - `TASK_WANDER_STANDARD` (`0x1444D4DC0`, wrapper `0x1444CA840`, hash `0x503859E25F493741`):
///   makes a dismissed ped stroll naturally along sidewalks/streets using navmesh.
/// - `TASK_GO_STRAIGHT_TO_COORD` (`0x1444E8930`, wrapper `0x1444C53D0`, hash `0x404713338D66876C`, `tid=0x39`).
/// - `TASK_ENTER_VEHICLE` (`0x144BFD0F0`, wrapper `0x144BF9D30`, hash `0x4A5BE6D558397AB4`, `tid=0x1E`).
/// - `TASK_LEAVE_VEHICLE` (`0x1444E1EA0` -> `0x1444E1F00`, `tid=0x35`, hash `0x5B6F41FD2C24319E`).
/// - `GetPedIntelligence` (`0x144DA10F0`) + `FindTaskActiveByType` (`0x144F3EA60`, verified via `0x144A980C0`):
///   read-only check whether a primary `aiTask` (e.g. `TASK_ID_CONTROL_MOVEMENT = 0x108`) is still active on `ped`.
pub const RVA_TASK_FOLLOW_NAV_MESH_TO_COORD: usize = 0x044E_80A0;
pub const ENTRY_TASK_FOLLOW_NAV_MESH_TO_COORD: &[u8] =
    &[0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC, 0x80, 0x05, 0x00];
pub const RVA_TASK_WANDER_STANDARD: usize = 0x044D_4DC0;
pub const ENTRY_TASK_WANDER_STANDARD: &[u8] =
    &[0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x81, 0xEC, 0x88, 0x00, 0x00, 0x00];
pub const RVA_GET_PED_INTELLIGENCE: usize = 0x04DA_10F0;
pub const ENTRY_GET_PED_INTELLIGENCE: &[u8] =
    &[0x89, 0xC8, 0x25, 0x00, 0x00, 0x3E, 0x00, 0x3D, 0x00, 0x00, 0x06, 0x00];
/// TLS-free ped clothing/body instance component lookup (`GetReqInfo(handle)` `0x144E59150`,
/// verified in `0x141D25A40` & `0x140F21D7A` where `byte [req_info + 0x2B] & 0x08` is `is_male`).
pub const RVA_GET_REQ_INFO: usize = 0x04E5_9150;
pub const ENTRY_GET_REQ_INFO: &[u8] =
    &[0x89, 0xC8, 0x25, 0x00, 0x00, 0x3E, 0x00, 0x3D, 0x00, 0x00];
pub const RVA_FIND_TASK_ACTIVE_BY_TYPE: usize = 0x04F3_EA60;
pub const ENTRY_FIND_TASK_ACTIVE_BY_TYPE: &[u8] =
    &[0x8B, 0x05, 0xF2, 0x57, 0xCF, 0x02, 0x4C, 0x8D, 0x0D, 0xA3, 0x65, 0xA1];
pub const TASK_ID_CONTROL_MOVEMENT: u32 = 0x108;
/// Verified `TASK_TURN_PED_TO_FACE_ENTITY` script task ID (`0x1444EC41C: mov r8d, 5`).
pub const TASK_ID_TURN_TO_FACE_ENTITY: u32 = 0x05;
/// Verified `CTaskEnterVehicle` script task ID passed to `GivePedTask` (`0x1458039AA: mov r8d, 0x30`)
/// and polled via `GET_SCRIPT_TASK_STATUS(ped, 0x30)` (`0x044F_5070`) in GTA 6's Taxi/RydeMe script (`d2601e252151e04b`).
pub const TASK_ID_ENTER_VEHICLE: u32 = 0x30;
/// Verified `CTaskVehicleGoToPointWithAvoidanceAutomobile` script task ID passed to `GiveVehicleDriveTask`
/// (`0x145C3A770: mov dword ptr [rsp + 0x30], 0xcd`) and polled via `GET_SCRIPT_TASK_STATUS(ped, 0xCD)` (`0x044F_5070`).
pub const TASK_ID_VEHICLE_DRIVE_TO_COORD: u32 = 0xCD;
/// Verified `TASK::GET_SCRIPT_TASK_STATUS(const EntityRef16* ped_ref, u32 script_task_id) -> i32`
/// (`0x1444F5070`, wrapper `0x1444BF470`, hash `0x79CD772A880E4147`).
/// Returns `0` (Waiting) or `1` (Performing) while active, `7` when finished/not running.
/// Automatically handles both ped tasks (`0x05`, `0x30`, `0x35`, `0x41`) and vehicle tasks (`0xCD`).
pub const RVA_GET_SCRIPT_TASK_STATUS: usize = 0x044F_5070;
pub const ENTRY_GET_SCRIPT_TASK_STATUS: &[u8] =
    &[0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x30, 0x48, 0x89, 0xCF, 0x89, 0xD1, 0xE8, 0xDF];
/// Verified `TASK::TASK_TURN_PED_TO_FACE_ENTITY(const EntityRef16* ped_ref, CEntity* target, i32 duration_ms)`
/// (`0x1444EC280`, wrapper `0x1444C4340`, hash `0xD0373A9A68626CC8`, `tid = 0x05`).
pub const RVA_TASK_TURN_PED_TO_FACE_ENTITY: usize = 0x044E_C280;
pub const ENTRY_TASK_TURN_PED_TO_FACE_ENTITY: &[u8] =
    &[0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x81, 0xEC, 0xA0, 0x00];
pub const DEFAULT_NAVMESH_FINAL_HEADING: f32 = 40_000.0;
pub const RVA_TASK_GO_STRAIGHT_TO_COORD: usize = 0x044E_8930;
pub const ENTRY_TASK_GO_STRAIGHT_TO_COORD: &[u8] = &[
    0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x81, 0xEC, 0xE8, 0x03, 0x00, 0x00, 0xC5, 0xF8, 0x29, 0xBC,
];
/// Verified real `TASK::TASK_ENTER_VEHICLE` (`0x145803700`, wrapper `0x144BFA020`,
/// hash `0xB92F63573DF1AF55`, `tid = 0x30`) used by GTA 6's Taxi/RydeMe scripts (`d2601e252151e04b`).
/// Translates script seat indices directly (`inc ebp`: `-1` driver -> `0`, `0` front passenger -> `1`).
pub const RVA_TASK_ENTER_VEHICLE: usize = 0x0580_3700;
pub const ENTRY_TASK_ENTER_VEHICLE: &[u8] =
    &[0x48, 0x81, 0xEC, 0xC8, 0x00, 0x00, 0x00, 0xC5, 0xF8, 0x28, 0x01, 0xC5];
pub const RVA_TASK_LEAVE_VEHICLE: usize = 0x044E_1EA0;
pub const ENTRY_TASK_LEAVE_VEHICLE: &[u8] =
    &[0x48, 0x83, 0xEC, 0x68, 0xC4, 0xC1, 0x78, 0x10, 0x01, 0x4C, 0x8D, 0x4C, 0x24, 0x50];
/// Verified `PED::SET_PED_INTO_VEHICLE(CPed* ped, const EntityRef16* veh_ref, i32 seat)`
/// (`0x144C03010`, wrapped by `0x144BF8EA0`, hash `0x61e3f9c208a4f29d`). `seat = -1` driver, `0` front passenger.
pub const RVA_SET_PED_INTO_VEHICLE: usize = 0x04C0_3010;
pub const ENTRY_SET_PED_INTO_VEHICLE: &[u8] =
    &[0x48, 0x83, 0xEC, 0x38, 0xC5, 0xF8, 0x10, 0x02, 0x48, 0x8D];
/// Verified `CVehicle::SetDoorLockState(veh_comp, lock_state, flag, skip_door_copy)` (`0x140FC5030`,
/// live-verified in `classic-mode`; NOT in `verify_entry_bytes` because `classic-mode` detours it
/// ahead of `intimacy` and passes `lock_state = 1` (`CARLOCK_UNLOCKED`) cleanly through to `orig`).
pub const RVA_SET_VEHICLE_LOCK_STATE: usize = 0x00FC_5030;

/// Verified Taxi & RydeMe (Uber) passenger-ride vehicle/ped setup natives disassembled directly
/// from `story000_script.rpf` (`d2601e252151e04b` `FUNC 0x3d4252`, `0x3d4892`, `0x4461b0`):
/// - `RVA_SET_VEH_LOCK_FLAG` (`0x0214_6120`, wrapper `0x4bf95f0`, hash `0xd9ccaff54577e7de`):
///   sets flag bit `44` (`0x2C`) on `CVehicleLockComponent` for passenger-ride entry.
/// - `RVA_SET_VEH_EXCLUSIVE_DRIVER` (`0x04A9_D860`, wrapper `0x4a931d0`, hash `0xc46b9c49394640ed`):
///   stores the driver pool handle in `veh_ext + 0xF30` (`SET_VEHICLE_EXCLUSIVE_DRIVER`).
/// - `RVA_SET_VEH_INDIVIDUAL_DOOR_LOCK` (`0x05E8_B5C0`, wrapper `0x4a93910`, hash `0x6a33bf09560e28ae`):
///   `SET_VEHICLE_INDIVIDUAL_DOORS_LOCKED(veh, door, lock)` (`0` driver, `1` front pass; `1` unlocked, `2` locked).
/// - `RVA_SET_PED_CONFIG_FLAG` (`0x0126_7310`, wrapper `0x4bd8670`, hash `0x40be3b9ce6ec01b3`):
///   `PED::SET_PED_CONFIG_FLAG(ped, flag, enabled)` (Taxi driver: `3/180/916/982/1032`, player: `539`).
/// - `RVA_SET_PED_REL_GROUP_HASH` (`0x0174_2A40`, wrapper `0x4bda5d0`, hash `0x7d62226d37f58b53`):
///   `PED::SET_PED_RELATIONSHIP_GROUP_HASH(ped, hash)` (Taxi driver group `0x52F3_C299`).
/// - `RVA_SET_PED_PASSENGER_OPT` (`0x0214_46D0`, wrapper `0x4bd8e60`, hash `0x1ea21dd31bb8ea95`):
///   player passenger-ride flag `(player, 3, 1, 1)` used in `d2601e252151e04b` `0x3d4dff`.
pub const RVA_SET_VEH_LOCK_FLAG: usize = 0x0214_6120;
pub const ENTRY_SET_VEH_LOCK_FLAG: &[u8] =
    &[0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x30, 0x48, 0x8B, 0x01, 0x48, 0x8B];
pub const RVA_SET_VEH_EXCLUSIVE_DRIVER: usize = 0x04A9_D860;
pub const ENTRY_SET_VEH_EXCLUSIVE_DRIVER: &[u8] =
    &[0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x30, 0x41, 0x83, 0xF8, 0x01, 0x77];
pub const RVA_SET_VEH_INDIVIDUAL_DOOR_LOCK: usize = 0x05E8_B5C0;
pub const ENTRY_SET_VEH_INDIVIDUAL_DOOR_LOCK: &[u8] =
    &[0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x38, 0x48, 0x8B, 0x01, 0x48];
pub const RVA_SET_PED_PASSENGER_OPT: usize = 0x0214_46D0;
pub const ENTRY_SET_PED_PASSENGER_OPT: &[u8] =
    &[0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x30, 0x48, 0x8B, 0x01, 0x48, 0x8B];
/// Verified Taxi/RydeMe driver relationship group hash (`d2601e252151e04b` `0x3d429a` & `0x4463dd`).
pub const REL_GROUP_TAXI_DRIVER: u32 = 0x52F3_C299;

/// Verified native GTA 6 `TASK_VEHICLE_*` driving & parking tasks (disassembled from `commands_task.cpp`
/// wrappers `0x1444C9250`, `0x1444C9390`, `0x1444C9C00`, `0x1444C9430`):
/// - `TASK_VEHICLE_DRIVE_TO_COORD` (Taxi/RydeMe: `0x05C3_A530` -> `0x05C3_A5D0`, wrapper `0x1444C9250`,
///   hash `0xEBCABA7C80DBE5F2`, `tid = 0xCD`; returns allocated `CTask*` != 0 on acceptance).
/// - `TASK_VEHICLE_DRIVE_TO_COORD_LONGRANGE` (`0x044D_A330`, wrapper `0x1444C9390`)
/// - `TASK_VEHICLE_PARK` (`0x044D_8670`, wrapper `0x1444C9C00`)
/// - `TASK_VEHICLE_DRIVE_WANDER` (`0x01B7_E0E0`, wrapper `0x1444C9430`)
pub const RVA_TASK_VEH_DRIVE_TO_COORD_TAXI: usize = 0x05C3_A530;
pub const ENTRY_TASK_VEH_DRIVE_TO_COORD_TAXI: &[u8] =
    &[0x48, 0x81, 0xEC, 0x98, 0x00, 0x00, 0x00, 0xC4, 0xC1, 0x78, 0x28, 0x10];
pub const RVA_TASK_VEH_DRIVE_TO_COORD: usize = 0x044D_A330;
pub const ENTRY_TASK_VEH_DRIVE_TO_COORD: &[u8] =
    &[0x48, 0x83, 0xEC, 0x78, 0xC4, 0xC1, 0x78, 0x28, 0x08, 0x4C];
pub const RVA_TASK_VEH_PARK: usize = 0x044D_8670;
pub const ENTRY_TASK_VEH_PARK: &[u8] =
    &[0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81];
pub const RVA_TASK_VEH_WANDER: usize = 0x01B7_E0E0;
pub const ENTRY_TASK_VEH_WANDER: &[u8] =
    &[0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC, 0xD0];
/// Default normal road-following driving flags (`DF_SDrivingMode` verified in `0x1444DA4B3` & `0x141B7E18C`).
pub const DRIVING_MODE_NORMAL: i32 = 0x0010_4083;
/// Taxi/RydeMe road-following driving flags verified in `d2601e252151e04b` (`0x3f2641` & `0x3f290d`).
pub const DRIVING_MODE_TAXI: i32 = 0x0010_4007;

/// Verified native GTA 6 `STREAMING` Anim Dictionary & `TASK::TASK_SCRIPTED_ANIMATION` RVAs
/// (live-verified in `mod-burglary/src/rva.rs` on `game_scarlett_master.exe` 1.0.2.1).
pub const RVA_GET_CURRENT_SCRIPT_HANDLER: usize = 0x00A5_4D90;
pub const ENTRY_GET_CURRENT_SCRIPT_HANDLER: &[u8] =
    &[0x56, 0x48, 0x83, 0xEC, 0x30, 0x48, 0x8D, 0x74, 0x24, 0x2C];
pub const RVA_DOES_ANIM_DICT_EXIST: usize = 0x0446_D550;
pub const ENTRY_DOES_ANIM_DICT_EXIST: &[u8] =
    &[0x56, 0x48, 0x83, 0xEC, 0x30, 0x85, 0xC9, 0x74, 0x5E, 0x48];
pub const RVA_REQUEST_ANIM_DICT: usize = 0x0446_BE10;
pub const ENTRY_REQUEST_ANIM_DICT: &[u8] =
    &[0x56, 0x57, 0x48, 0x83, 0xEC, 0x68, 0x85, 0xC9, 0x0F, 0x84];
pub const RVA_HAS_ANIM_DICT_LOADED: usize = 0x0446_CCC0;
pub const ENTRY_HAS_ANIM_DICT_LOADED: &[u8] =
    &[0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x85, 0xC9, 0x0F, 0x84];
pub const RVA_REMOVE_ANIM_DICT: usize = 0x0446_C130;
pub const ENTRY_REMOVE_ANIM_DICT: &[u8] =
    &[0x56, 0x48, 0x83, 0xEC, 0x30, 0x85, 0xC9, 0x0F, 0x84, 0x8B];
pub const RVA_GET_ANIM_CLIP: usize = 0x0139_6220;
pub const ENTRY_GET_ANIM_CLIP: &[u8] =
    &[0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x40];
pub const RVA_TASK_SCRIPTED_ANIM: usize = 0x044F_2930;
pub const ENTRY_TASK_SCRIPTED_ANIM: &[u8] =
    &[0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57];

/// Verified native bottom-center Mission Objectives (`uiObjectivesDataProvider`, live-proven in `mod-burglary`).
pub const RVA_OBJ_PROVIDER_PTR: usize = 0x09E2_4DE8;
pub const RVA_UIFEED_TYPE4_AUX_PTR: usize = 0x09E2_4DC8;
pub const RVA_OBJ_SET_STRING: usize = 0x0150_4870;
pub const ENTRY_OBJ_SET_STRING: &[u8] = &[0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x48, 0x8D, 0x44, 0x24];
pub const RVA_OBJ_SHOW: usize = 0x0150_3450;
pub const ENTRY_OBJ_SHOW: &[u8] = &[0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x48, 0x89, 0xCE, 0x8A];
pub const RVA_OBJ_HIDE: usize = 0x0239_6E80;
pub const ENTRY_OBJ_HIDE: &[u8] = &[0x80, 0xB9, 0x35, 0x05, 0x00, 0x00, 0x01, 0x75, 0x1B, 0xC7];
pub const RVA_OBJ_SET_CACHED: usize = 0x0239_6E20;
pub const ENTRY_OBJ_SET_CACHED: &[u8] = &[0x56, 0x48, 0x83, 0xEC, 0x30, 0x48, 0x89, 0xCE, 0x48, 0x8D];
pub const RVA_OBJ_CLEAR_CACHED: usize = 0x0239_6E60;
pub const ENTRY_OBJ_CLEAR_CACHED: &[u8] = &[0x80, 0xB9, 0x30, 0x03, 0x00, 0x00, 0x00, 0x74, 0x0F, 0x48];

/// Verified native GTA 6 `CBlipManager` + `CGpsManager` (live-verified in `mod-burglary/src/rva.rs`).
pub const RVA_BLIP_GET_MGR: usize = 0x00C1_A840;
pub const ENTRY_BLIP_GET_MGR: &[u8] = &[0x48, 0x8B, 0x05, 0x89, 0x03, 0xD8, 0x08, 0xC3, 0xCC, 0xCC];
pub const RVA_BLIP_CREATE: usize = 0x00C1_C150;
pub const ENTRY_BLIP_CREATE: &[u8] = &[0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x28, 0x49];
pub const RVA_BLIP_DESTROY: usize = 0x001F_13D0;
pub const ENTRY_BLIP_DESTROY: &[u8] = &[0x56, 0x48, 0x83, 0xEC, 0x20, 0x85, 0xD2, 0x74, 0x1D, 0x48];
pub const RVA_BLIP_FROM_HANDLE: usize = 0x0154_46D0;
pub const ENTRY_BLIP_FROM_HANDLE: &[u8] = &[0x56, 0x48, 0x83, 0xEC, 0x20, 0x89, 0xCE, 0xE8, 0x64, 0x44];
pub const RVA_BLIP_SET_SPRITE: usize = 0x00C1_BA00;
pub const ENTRY_BLIP_SET_SPRITE: &[u8] = &[0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x30, 0x85, 0xD2, 0x0F];
pub const RVA_BLIP_ADD_MODIFIER: usize = 0x00C1_BB10;
pub const ENTRY_BLIP_ADD_MODIFIER: &[u8] = &[0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x8A, 0x81, 0x4B, 0x01];
pub const RVA_BLIP_SET_NAME: usize = 0x00C1_B770;
pub const ENTRY_BLIP_SET_NAME: &[u8] = &[0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x20, 0x8A, 0x81, 0x4B];
pub const RVA_BLIP_MAKE_STR: usize = 0x0375_E010;
pub const ENTRY_BLIP_MAKE_STR: &[u8] = &[0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x28, 0x48];
pub const RVA_BLIP_FREE_STR: usize = 0x00C1_B950;
pub const ENTRY_BLIP_FREE_STR: &[u8] = &[0x56, 0x48, 0x83, 0xEC, 0x20, 0x31, 0xD2, 0x48, 0x89, 0xCE];
pub const RVA_BLIP_SET_COORDS: usize = 0x044E_F2D0;
pub const ENTRY_BLIP_SET_COORDS: &[u8] = &[0x56, 0x48, 0x83, 0xEC, 0x30, 0x48, 0x89, 0xD6, 0xE8, 0xF3];
pub const RVA_GPS_SET_BLIP: usize = 0x022D_DFD0;
pub const ENTRY_GPS_SET_BLIP: &[u8] = &[0x89, 0x91, 0xBC, 0x04, 0x00, 0x00, 0x48, 0x8B, 0x89, 0xF0];
pub const RVA_MAP_SET_BLIP_ROUTE: usize = 0x02D1_EC70;
pub const ENTRY_MAP_SET_BLIP_ROUTE: &[u8] = &[0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC, 0xD8, 0x00, 0x00];
pub const RVA_GPS_CLEAR_ROUTE: usize = 0x02A7_8F40;
pub const ENTRY_GPS_CLEAR_ROUTE: &[u8] = &[0xE9, 0x0B, 0x00, 0x00, 0x00, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC];
const RVA_BLIP_COORD_SRC_VTABLE: usize = 0x066E_0090;
const RVA_GPS_MGR_PTR: usize = 0x074F_C260;
const RVA_GPS_ROUTE_MGR_PTR: usize = 0x07BC_7E88;
pub const GPS_ROUTE_COLOR_MISSION: u32 = 0x0490_DEB3;

/// Verified native GTA 6 `CInventory` cash removal & HUD refresh RVAs (`game_scarlett_master.exe` 1.0.2.1,
/// cross-verified with `mod-burglary/src/rva.rs` and `0x142EC18F0` / `0x142ED7155` / `0x142FA05C7`).
pub const RVA_GET_LOCAL_INVENTORY: usize = 0x00D0_C870;
pub const ENTRY_GET_LOCAL_INVENTORY: &[u8] = &[0x48, 0x8B, 0x05, 0xC1, 0xA5, 0xE4, 0x09, 0x48, 0x85, 0xC0];
pub const RVA_GET_PED_INVENTORY: usize = 0x004D_D470;
pub const ENTRY_GET_PED_INVENTORY: &[u8] = &[0x48, 0x83, 0xEC, 0x28, 0xE8, 0x17, 0x00, 0x00, 0x00, 0x48];
pub const RVA_ITEM_DEF_DB_PTR: usize = 0x0ABB_75A0;
pub const RVA_ITEM_DEF_MGR_FIND: usize = 0x00B1_ED80;
pub const ENTRY_ITEM_DEF_MGR_FIND: &[u8] = &[0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x89, 0xD6, 0x48, 0x89];
pub const RVA_GET_CURRENCY_BALANCE: usize = 0x00B1_EF00;
pub const ENTRY_GET_CURRENCY_BALANCE: &[u8] = &[0x56, 0x57, 0x53, 0x48, 0x81, 0xEC, 0xA0, 0x00, 0x00, 0x00];
pub const RVA_GET_TOTAL_CASH: usize = 0x00B7_CA30;
pub const ENTRY_GET_TOTAL_CASH: &[u8] = &[0x48, 0x83, 0xEC, 0x28, 0x48, 0x8B, 0x05, 0xFD, 0xA3, 0xFD];
pub const RVA_IS_SP_CURRENCY_INV: usize = 0x00B7_CB20;
pub const ENTRY_IS_SP_CURRENCY_INV: &[u8] = &[0x48, 0x83, 0xEC, 0x28, 0x48, 0x8B, 0x01, 0xFF, 0x50, 0x08];
pub const RVA_HUD_REFRESH_ALL_CASH: usize = 0x05B7_6B10;
pub const ENTRY_HUD_REFRESH_ALL_CASH: &[u8] = &[0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x40, 0xE8, 0xF4, 0x5D];
pub const RVA_HUD_SYNC_CASH: usize = 0x05A8_20C0;
pub const ENTRY_HUD_SYNC_CASH: &[u8] = &[0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0xBA, 0x83, 0x70, 0x40];
/// `CInventory::RemoveItemAutoResolve(inv, out_op_id, item_hash, qty, container_filter, reason_hash, flag_ptr, extra_u32)`.
pub const RVA_INV_REMOVE_ITEM_AUTO: usize = 0x02EC_18F0;
pub const ENTRY_INV_REMOVE_ITEM_AUTO: &[u8] = &[0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57];
/// `CInventory::AddItemAutoResolve(inv, out_op_id, item_hash, qty, reason_hash, flag_ptr)` (`0x142EC47E0`,
/// live-verified in `mod-burglary` to credit persisted spendable Green Wallet cash `0x96F2_DE61`).
pub const RVA_INV_ADD_ITEM_AUTO: usize = 0x02EC_47E0;
pub const ENTRY_INV_ADD_ITEM_AUTO: &[u8] = &[0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57];

pub const HASH_CURRENCY_CAT: u32 = 0x7C40_7083;
pub const HASH_SP_CASH_96F2: u32 = 0x96F2_DE61;
pub const INV_REMOVE_CONTAINER_FILTER: u32 = 0xA121_2100;
pub const INV_REMOVE_REASON_SPEND: u32 = 0x518E_5C1C;
pub const INV_GRANT_REASON_DEFAULT: u32 = 0xBC94_03C8;

// --- Verified globals ---
pub const RVA_PLAYER_PED: usize = 0x0AB5_6E38;
pub const RVA_PED_POOL: usize = 0x0ABB_6918;
/// `CVehiclePool` (`0x14ABBE8C8`, verified at `0x141D32DE9` & `0x140008C36`, `[veh + 0x30] == 2`,
/// same `fwBasePool` layout as `RVA_PED_POOL`).
pub const RVA_VEHICLE_POOL: usize = 0x0ABB_E8C8;
/// `CVehicle::GetNumSeats(CVehicle*) -> u32` (`0x1450E1770`, verified from `TASK_ENTER_VEHICLE`
/// `0x144BFD0F0` -> `0x141CA78DF` -> `0x1450E1770`, reads `[CVehicleModelInfo + 0x83C]`).
pub const RVA_VEH_GET_NUM_SEATS: usize = 0x050E_1770;
pub const ENTRY_VEH_GET_NUM_SEATS: &[u8] = &[0x48, 0x83, 0xEC, 0x28, 0xE8, 0x37, 0x4B, 0xCD, 0xFF, 0x48];
/// `GetSeatManager(veh_entity_id: u32) -> usize` (`0x144EB3780`) + `GetPedInSeat(seat_mgr + 0x40, seat + 1) -> CPed*`
/// (`0x144DB6390`), verified directly inside `VEHICLE::GET_PED_IN_VEHICLE_SEAT` (`0x144AAE900`).
pub const RVA_GET_SEAT_MANAGER: usize = 0x04EB_3780;
pub const ENTRY_GET_SEAT_MANAGER: &[u8] =
    &[0xB8, 0x11, 0x05, 0x00, 0x00, 0x48, 0x8D, 0x15, 0x24, 0xBC, 0xD0, 0x05];
pub const RVA_GET_PED_IN_SEAT: usize = 0x04DB_6390;
pub const ENTRY_GET_PED_IN_SEAT: &[u8] =
    &[0x83, 0xFA, 0x0F, 0x77, 0x5F, 0x89, 0xD0, 0x8B, 0x54, 0x81, 0x44, 0x48];
/// `CObjectPool` (`0x14ABBE2E8`, verified at `0x145AD8EC0`: `joaat("Object") == 0x39958261`, stride `0x110`,
/// `[obj + 0x30] == 4`, same `fwBasePool` layout as `RVA_PED_POOL`).
pub const RVA_OBJECT_POOL: usize = 0x0ABB_E2E8;
/// `CBuildingPool` (`0x14A9EC938`, verified at `0x145AD8E40`: `joaat("Building") == 0x5411E15C`, stride `0xE0`,
/// `[bldg + 0x30] == 1` via `0x145AD7BE0` -> `RVA_ENTITY_KIND_POOL_TABLE + 1*8`, same `fwBasePool` layout).
pub const RVA_BUILDING_POOL: usize = 0x0A9E_C938;
pub const RVA_COMP_MUL: usize = 0x0ABB_EECC;
pub const RVA_COMP_TABLE: usize = 0x0ABB_EED8;
pub const RVA_COMP_POOL: usize = 0x0ABB_EEE8;

// Model map globals (verified in `swap/wears.rs`)
const RVA_MAP_COUNT: usize = 0x076D_5CD4;
const RVA_MAP_BUCKETS: usize = 0x076D_5CD8;
const RVA_IN_USE: usize = 0x076D_5CC0;
const RVA_RECORDS: usize = 0x076D_5C98;
const RVA_STRIDE: usize = 0x076D_5CA0;
const BUCKET_STRIDE: usize = 0x58;
const NO_MODEL: u32 = 0x003F_FFFF;

/// Verified 64-bit `mm3_64` model keys (`MANDY-MOD-PLAN.md`, `wardrobe.rs`, `swap/wears.rs`).
pub const MANDY_MODEL_KEY: u64 = 0x9546_0BFD_B390_7738;
pub const VICKI_MODEL_KEY: u64 = 0x6307_3D1E_E4A0_783A;
pub const JASON_MODEL_KEY: u64 = 0xFBF1_DAE4_1545_B75D;
pub const LUCIA_MODEL_KEY: u64 = 0x6B13_B6B4_3F95_9856;
/// Dancer ped model (`packs.rpf@3a60010`, proven in `swap/wears.rs:679`) that defines Mandy's exact
/// skin-tone-matched female genitals `0x1ee1_efb2` (parent `0x7f6c_d8ad` -> `bodygenitalsgen_fr1_008`,
/// lower diffuse `0x02c1b0930d8c1f3f`, byte-for-byte identical to Mandy's own `bodylowers` `0x2d33_8191`).
pub const MANDY_TONE_MODEL_KEY: u64 = 0x60C2_ED33_168C_A0AB;
/// Universal `fr1` nude pack (`packs.rpf@123e010`, `joaat=0x90e5d421`): defines ALL 4 shared `fr1`
/// nipple tones (`0x768f20fb`, `0x1e0360b1`, `0xc13281a0`, `0x42d6759a`) + exact diffuse-matched
/// `FEM_GENITALS` for Light Caucasian (`0x1ee1efb2`), Deep Brown (`0xcda1a082`), Olive/Latina
/// (`0x2b55a578`), and Fair/Asian (`0xf4e0c036`).
pub const ALL_TONES_NUDE_MODEL_KEY: u64 = 0x0C33_6006_DF26_28F4;
/// Vicki-tone nude pack (`packs.rpf@42a1010`, `joaat=0x0fa8550e`): defines Vicki's exact tanned
/// `FEM_GENITALS` (`0x0d0f4c0d`, live-verified in `wardrobe-genitals`).
pub const VICKI_GENITALS_MODEL_KEY: u64 = 0x701B_45EC_E9EE_F895;
/// Named `mr1` male genital source packs verified against `packs.rpf` (`SLOT_MALE_GENITALS = 0x2A7A_13A4`,
/// shared template `0xDC0F_0754` -> `bodygenitalsgen_mr1_000_regular_ws00_full`):
/// - Caucasian / Light-Tan (`0xF0B4_20A0`, `Base`): `cs_naked_john` (`@3947010`)
/// - Deep Brown / Black (`0x557E_EA34`, `Base`): `cs_boobie_ike` (`@3231010`)
/// - Olive / Latino / Middle Eastern (`0x1D30_F999`, `Base`): `cs_omar_dawoud` (`@39b3010`)
/// - Fair / Pale / Asian (`0x0E67_5C06`, `Base`): `cs_bert` (`@31e0010`)
pub const MALE_GEN_CAU_MODEL_KEY: u64 = 0x2A48_446C_69F9_D5FA;
pub const MALE_GEN_BLK_MODEL_KEY: u64 = 0x1AC3_3233_2A7E_7C3F;
pub const MALE_GEN_TAN_MODEL_KEY: u64 = 0x8137_9303_F4EC_ADD1;
pub const MALE_GEN_FAIR_MODEL_KEY: u64 = 0x2B7C_732F_AAC1_D224;
/// Where a model record keeps the hash its outfits are filed under (`swap/wears.rs`).
const RECORD_WARDROBE_OFF: usize = 0x21C;

/// Verified entity offsets.
pub const ENT_MODEL_INFO_OFF: usize = 0x20;
pub const ENT_KIND_OFF: usize = 0x30;
/// `CEntity` flags word (`bit 0 = IS_VISIBLE`, verified in `CEntity::SetIsVisibleForModule` `0x140B19CC0`).
pub const ENT_FLAGS_OFF: usize = 0x34;
pub const ENT_RIGHT_OFF: usize = 0x40;
pub const ENT_FWD_OFF: usize = 0x50;
pub const ENT_UP_OFF: usize = 0x60;
pub const ENT_POS_OFF: usize = 0x70;
pub const ENT_HANDLE_OFF: usize = 0x9C;

/// Verified `CBaseModelInfo` (`fwArchetype`) offsets (`game_scarlett_master.exe` 1.0.2.1):
/// - `+0x30`: `m_bbMin` (`Vec4`, verified at `0x1413CE784` & `0x14053D6BC`).
/// - `+0x40`: `m_bbMax` (`Vec4`, verified at `0x1413CE789` & `0x14053D6C9`; `0x1413CE7C0` computes half-extents).
/// - `+0x60`: `m_key64` (64-bit `mm3_64` archetype hash, verified at `0x145247B4A`).
pub const MI_BB_MIN_OFF: usize = 0x30;
pub const MI_BB_MAX_OFF: usize = 0x40;
pub const MI_KEY64_OFF: usize = 0x60;
/// Verified `CPedModelInfo` species & gender offsets (`0x1433AB070`, `0x1427BCD34`, `0x144EAD9E0`):
/// - `+0x264`: `u32` species hash (`0` or `0xF6A7_0676 = joaat32("species_human")` for humans).
/// - `+0x294`: `u8` archetype flags (`bit 2 = 0x04` set => `"male"`, clear => `"female"`).
/// Per-instance override on `GetReqInfo(handle)` (`0x141D25A40`, `0x140F21D7A`):
/// - `+0x2B`: `u8` instance flags (`bit 3 = 0x08` set => `"male"`, clear => `"female"`).
pub const MI_SPECIES_OFF: usize = 0x264;
pub const MI_GENDER_FLAGS_OFF: usize = 0x294;
pub const REQ_INFO_GENDER_FLAGS_OFF: usize = 0x2B;
pub const PED_SPECIES_HUMAN: u32 = 0xF6A7_0676;

#[inline]
pub fn base() -> usize {
    BASE.load(Ordering::Acquire)
}

#[inline]
pub fn is_valid_ptr(addr: usize) -> bool {
    addr >= 0x1_0000 && addr < 0x0000_7FFF_FFFF_0000
}

#[inline]
pub unsafe fn rd<T: Copy>(addr: usize) -> Option<T> {
    if !is_valid_ptr(addr) {
        return None;
    }
    Some(unsafe { (addr as *const T).read_unaligned() })
}

#[inline]
pub unsafe fn wr<T: Copy>(addr: usize, val: T) {
    if is_valid_ptr(addr) {
        unsafe { (addr as *mut T).write_unaligned(val) };
    }
}

#[inline]
pub fn check_bytes(addr: usize, expected: &[u8]) -> bool {
    if !is_valid_ptr(addr) {
        return false;
    }
    let slice = unsafe { std::slice::from_raw_parts(addr as *const u8, expected.len()) };
    slice == expected
}

/// Checks all required entry-byte signatures before installing any hook.
/// (`aud_speech_line_play_q` is checked separately because diagnostics builds of `apps/larp` may hook it.)
pub fn verify_all_entries(b: usize) -> Result<(), String> {
    let table: &[(&str, usize, &[u8])] = &[
        ("crSkeleton::Update", RVA_CR_SKELETON_UPDATE, ENTRY_CR_SKELETON_UPDATE),
        ("crSkeleton::PoseAndUpdateFused", RVA_CR_SKELETON_POSE_UPDATE, ENTRY_CR_SKELETON_POSE_UPDATE),
        ("crExpressions::ProcessAll", RVA_CR_EXPR_PROCESS_ALL, ENTRY_CR_EXPR_PROCESS_ALL),
        ("crSkeleton::ComputeBoneObj", RVA_COMPUTE_BONE_OBJ, ENTRY_COMPUTE_BONE_OBJ),
        ("smhGroomInstance::UpdateBBox", RVA_SMH_UPDATE_BBOX, ENTRY_SMH_UPDATE_BBOX),
        ("smhGroomInstance::PackBBox", RVA_SMH_PACK_BBOX, ENTRY_SMH_PACK_BBOX),
        ("smhGroom::ComputeSkinnedBBox", RVA_SMH_COMPUTE_BBOX, ENTRY_SMH_COMPUTE_BBOX),
        ("smhGroomInstance::BuildSimDispatch", RVA_SMH_BUILD_SIM_DISPATCH, ENTRY_SMH_BUILD_SIM_DISPATCH),
        ("CAnimDirectorComponentSecMo::SyncNodeFlags", RVA_SECMO_SYNC_NODE_FLAGS, ENTRY_SECMO_SYNC_NODE_FLAGS),
        ("CAnimDirectorComponentSecMo::InitNodeFlags", RVA_SECMO_INIT_NODE_FLAGS, ENTRY_SECMO_INIT_NODE_FLAGS),
        ("camManager::PropagateFrame", RVA_PROPAGATE_FRAME, ENTRY_PROPAGATE_FRAME),
        ("scrThread::UpdateAll", RVA_SCR_UPDATE_ALL, ENTRY_SCR_UPDATE_ALL),
        ("scrFiberScheduler::DrainPending", RVA_SCR_FIBER_DRAIN, ENTRY_SCR_FIBER_DRAIN),
        ("CConversationDirector::Update", RVA_CONV_DIR_UPDATE, ENTRY_CONV_DIR_UPDATE),
        ("audNorthAudioEngine::UnPause", RVA_AUDIO_UNPAUSE, ENTRY_AUDIO_UNPAUSE),
        ("audNorthAudioEngine::PauseStreams", RVA_AUDIO_PAUSE_STREAMS, ENTRY_AUDIO_PAUSE_STREAMS),
        ("audNorthAudioEngine::UnPauseStreams", RVA_AUDIO_UNPAUSE_STREAMS, ENTRY_AUDIO_PAUSE_STREAMS),
        ("ComputeSpeechTimerId", RVA_COMPUTE_SPEECH_TIMER_ID, ENTRY_COMPUTE_SPEECH_TIMER_ID),
        ("GetAudioEngine", RVA_GET_AUDIO_ENGINE, ENTRY_GET_AUDIO_ENGINE),
        ("fwTimer::AddPauseRequest", RVA_TIMER_ADD_PAUSE_REQ, ENTRY_TIMER_ADD_PAUSE_REQ),
        ("fwTimer::RemovePauseRequest", RVA_TIMER_REMOVE_PAUSE_REQ, ENTRY_TIMER_REMOVE_PAUSE_REQ),
        ("CAnimSceneManager::Update", RVA_ANIM_SCENE_MGR_UPDATE, ENTRY_ANIM_SCENE_MGR_UPDATE),
        ("CAnimSceneManager::UpdateStage", RVA_ANIM_SCENE_UPDATE_STAGE, ENTRY_ANIM_SCENE_UPDATE_STAGE),
        ("CAnimSceneManager::UpdateEventsStage", RVA_ANIM_SCENE_EVENTS_STAGE, ENTRY_ANIM_SCENE_EVENTS_STAGE),
        ("CAnimSceneEntity::UpdateAllStages", RVA_ANIM_SCENE_ENTITY_STAGE, ENTRY_ANIM_SCENE_ENTITY_STAGE),
        ("CAnimSceneManager::DrainDeferredCommands", RVA_ANIM_SCENE_DRAIN_CMDS, ENTRY_ANIM_SCENE_DRAIN_CMDS),
        ("aiTaskTree::UpdateTask", RVA_AI_TASK_UPDATE, ENTRY_AI_TASK_UPDATE),
        ("fwAnimDirector::UpdateMotionTree", RVA_ANIM_DIR_UPDATE_MOTION, ENTRY_ANIM_DIR_UPDATE_MOTION),
        ("CPed::SetMatrix", RVA_PED_SET_MATRIX, ENTRY_PED_SET_MATRIX),
        ("CEntity::SetPosition", RVA_ENTITY_SET_POSITION, ENTRY_ENTITY_SET_POSITION),
        ("EveryFrameStreamTick", RVA_EVERY_FRAME_STREAM, ENTRY_EVERY_FRAME_STREAM),
        ("Native::GET_GAME_TIMER", RVA_NATIVE_GET_GAME_TIMER, ENTRY_NATIVE_SIMPLE_TIMER),
        ("Native::GET_UNSCALED_TIMER", RVA_NATIVE_GET_UNSCALED_TIMER, ENTRY_NATIVE_SIMPLE_TIMER),
        ("Native::GET_FRAME_COUNT", RVA_NATIVE_GET_FRAME_COUNT, ENTRY_NATIVE_SIMPLE_TIMER),
        ("Native::GET_GAME_TIMER_SECS", RVA_NATIVE_GET_GAME_TIMER_SECS, ENTRY_NATIVE_GET_GAME_TIMER_SECS),
        ("PedCompIsReqMode", RVA_PED_COMP_IS_REQ_MODE, ENTRY_PED_COMP_IS_REQ_MODE),
        ("GetEntitySkeleton", RVA_GET_ENTITY_SKELETON, ENTRY_GET_ENTITY_SKELETON),
        ("GetBoneIndexFromTag", RVA_GET_BONE_IDX_FROM_TAG, ENTRY_GET_BONE_IDX_FROM_TAG),
        ("GetEntityBonePosition", RVA_GET_ENTITY_BONE_POS, ENTRY_GET_ENTITY_BONE_POS),
        ("PutPiece", RVA_PUT_PIECE, ENTRY_PUT_PIECE),
        ("ItemDef", RVA_ITEM_DEF, ENTRY_ITEM_DEF),
        ("Unlock", RVA_UNLOCK, ENTRY_UNLOCK),
        ("DefaultLook", RVA_DEFAULT_LOOK, ENTRY_DEFAULT_LOOK),
        ("LoadLook", RVA_LOAD_LOOK, ENTRY_LOAD_LOOK),
        ("fwuiDynamicList::GetStaticParStructure", RVA_DYNAMIC_LIST_GET_PAR_STRUCT, ENTRY_DYNAMIC_LIST_GET_PAR_STRUCT),
        ("fwuiDynamicList::Ctor", RVA_DYNAMIC_LIST_CTOR, ENTRY_DYNAMIC_LIST_CTOR),
        ("fwuiDynamicList::ResizeElements", RVA_DYNAMIC_LIST_RESIZE, ENTRY_DYNAMIC_LIST_RESIZE),
        ("fwuiDynamicList::SetElement", RVA_DYNAMIC_LIST_SET_ELEMENT, ENTRY_DYNAMIC_LIST_SET_ELEMENT),
        ("fwuiDynamicList::GetSlotIndex", RVA_DYNAMIC_LIST_GET_SLOT, ENTRY_DYNAMIC_LIST_GET_SLOT),
        ("EntityToRef16", RVA_ENTITY_TO_REF16, ENTRY_ENTITY_TO_REF16),
        ("FreezeEntity", RVA_FREEZE_ENTITY, ENTRY_FREEZE_ENTITY),
        ("SetEntityCollision", RVA_SET_ENTITY_COLLISION, ENTRY_SET_ENTITY_COLLISION),
        ("WorldProbe::Ctor", RVA_WORLD_PROBE_CTOR, ENTRY_WORLD_PROBE_CTOR),
        ("WorldProbe::GetProbe", RVA_WORLD_PROBE_GET, ENTRY_WORLD_PROBE_GET),
        ("WorldProbe::SetStartAndEnd", RVA_WORLD_PROBE_SET_SE, ENTRY_WORLD_PROBE_SET_SE),
        ("WorldProbe::SetResults", RVA_WORLD_PROBE_SET_RES, ENTRY_WORLD_PROBE_SET_RES),
        ("WorldProbe::SubmitSync", RVA_WORLD_PROBE_SUBMIT, ENTRY_WORLD_PROBE_SUBMIT),
        ("GetInteriorAtCoords", RVA_GET_INTERIOR_AT_COORDS, ENTRY_GET_INTERIOR_AT_COORDS),
        ("GetDoorEntity", RVA_GET_DOOR_ENTITY, ENTRY_GET_DOOR_ENTITY),
        ("SetEntityVisibleForModule", RVA_SET_ENTITY_VISIBLE_MODULE, ENTRY_SET_ENTITY_VISIBLE_MODULE),
        ("SetEntityCoords", RVA_SET_ENTITY_COORDS, ENTRY_SET_ENTITY_COORDS),
        ("ClearPedTasksImm", RVA_CLEAR_PED_TASKS_IMM, ENTRY_CLEAR_PED_TASKS_IMM),
        ("ClearPedTasks", RVA_CLEAR_PED_TASKS, ENTRY_CLEAR_PED_TASKS),
        ("ClearPedTasksImmReal", RVA_CLEAR_PED_TASKS_IMM_REAL, ENTRY_CLEAR_PED_TASKS_IMM_REAL),
        ("StopAnimTask", RVA_STOP_ANIM_TASK, ENTRY_STOP_ANIM_TASK),
        ("FeedPostType1", RVA_FEED_POST_TYPE1, ENTRY_FEED_POST_TYPE1),
        ("ModalItemCtor", RVA_MODAL_ITEM_CTOR, ENTRY_MODAL_ITEM_CTOR),
        ("FeedPostModal", RVA_FEED_POST_MODAL, ENTRY_FEED_POST_MODAL),
        ("FeedDismiss", RVA_FEED_DISMISS, ENTRY_FEED_DISMISS),
        ("UIEventBus::Dispatch", RVA_UI_EVENT_BUS_DISPATCH, ENTRY_UI_EVENT_BUS_DISPATCH),
        ("SpeechInitParams::ctor", RVA_SPEECH_INIT_PARAMS_CTOR, ENTRY_SPEECH_INIT_PARAMS_CTOR),
        ("SpeechInitParams::SetParams", RVA_SPEECH_SET_PARAMS, ENTRY_SPEECH_SET_PARAMS),
        ("SpeechInitParams::dtor", RVA_SPEECH_INIT_PARAMS_DTOR, ENTRY_SPEECH_INIT_PARAMS_DTOR),
        ("sysMemAllocator::Free", RVA_SYS_MEM_FREE, ENTRY_SYS_MEM_FREE),
        ("PlayPedSpeech", RVA_PLAY_PED_SPEECH, ENTRY_PLAY_PED_SPEECH),
        ("SpeechHandle::ctor", RVA_SPEECH_HANDLE_CTOR, ENTRY_SPEECH_HANDLE_CTOR),
        ("SpeechHandle::Resolve", RVA_SPEECH_HANDLE_RESOLVE, ENTRY_SPEECH_HANDLE_RESOLVE),
        ("StopSpeechHandle", RVA_STOP_SPEECH_HANDLE, ENTRY_STOP_SPEECH_HANDLE),
        ("SpeechHandle::dtor", RVA_SPEECH_HANDLE_DTOR, ENTRY_SPEECH_HANDLE_DTOR),
        ("GetSpeechBankId", RVA_SPEECH_GET_BANK_ID, ENTRY_SPEECH_GET_BANK_ID),
        ("RequestVocalizationBank", RVA_SPEECH_REQUEST_BANK, ENTRY_SPEECH_REQUEST_BANK),
        ("LoadVocalizationBank", RVA_SPEECH_LOAD_BANK, ENTRY_SPEECH_LOAD_BANK),
        ("GetWaveSlotByHandle", RVA_SPEECH_GET_WAVE_SLOT, ENTRY_SPEECH_GET_WAVE_SLOT),
        ("ReleaseVocalizationBank", RVA_SPEECH_RELEASE_BANK, ENTRY_SPEECH_RELEASE_BANK),
        ("UIItemCreator::OnFullRefresh", RVA_UI_ITEM_CREATOR_FULL_REFRESH, ENTRY_UI_ITEM_CREATOR_FULL_REFRESH),
        ("UIItemCreator::OnCollectionChanged", RVA_UI_ITEM_CREATOR_COLL_CHANGED, ENTRY_UI_ITEM_CREATOR_COLL_CHANGED),
        ("UIObjTemplate::OnFullRefresh", RVA_UI_OBJ_TEMPLATE_FULL_REFRESH, ENTRY_UI_OBJ_TEMPLATE_FULL_REFRESH),
        ("UIDataModelPath::Canonicalize", RVA_UI_DATAMODEL_PATH_CANONICALIZE, ENTRY_UI_DATAMODEL_PATH_CANONICALIZE),
        ("UIItemCreator::CreateAndInsertUIItem", RVA_UI_ITEM_CREATOR_CREATE_ITEM, ENTRY_UI_ITEM_CREATOR_CREATE_ITEM),
        ("UIItemCreator::ClearUIItems", RVA_UI_ITEM_CREATOR_CLEAR_ITEMS, ENTRY_UI_ITEM_CREATOR_CLEAR_ITEMS),
        ("GetUIContainerInterfaceId", RVA_UI_GET_CONTAINER_IFACE_ID, ENTRY_UI_GET_CONTAINER_IFACE_ID),
        // Note: `UIScriptEventMgr::PushEvent` (`0x01B9_6760`) may already carry `wardrobe.rs`'s 14-byte
        // `FF 25 00 00 00 00 <addr>` detour; `lib.rs::install_or_chain_detour` verifies either pristine
        // entry bytes or a valid `FF 25` jump and chains cleanly onto it.
        ("parStructure::RegisterStatic", RVA_PAR_REGISTER_STATIC, ENTRY_PAR_REGISTER_STATIC),
        ("CreateParDataModelNode", RVA_CREATE_PAR_DATAMODEL_NODE, ENTRY_CREATE_PAR_DATAMODEL_NODE),
        ("CParDataModelNode::Bind", RVA_PAR_DATAMODEL_BIND, ENTRY_PAR_DATAMODEL_BIND),
        ("UIDataModelMgr::RegisterRoot", RVA_UI_DATAMODEL_REGISTER_ROOT, ENTRY_UI_DATAMODEL_REGISTER_ROOT),
        ("UIDataModel::BuildPropertyPathKey", RVA_UI_DATAMODEL_BUILD_PATH, ENTRY_UI_DATAMODEL_BUILD_PATH),
        ("UIDataModelMgr::NotifyPropertyChanged", RVA_UI_DATAMODEL_NOTIFY_PROP, ENTRY_UI_DATAMODEL_NOTIFY_PROP),
        ("UIDataModel::PushPropertyToTarget", RVA_UI_DATAMODEL_PUSH_PROP, ENTRY_UI_DATAMODEL_PUSH_PROP),
        ("atHashStringNamespace::Hash", RVA_HASH32_NS, ENTRY_HASH32_NS),
        ("atHashString64Namespace::Hash", RVA_HASH64_NS, ENTRY_HASH64_NS),
        ("REQUEST_UIAPP_TRANSITION_BY_HASH", RVA_REQUEST_UIAPP_TRANSITION, ENTRY_REQUEST_UIAPP_TRANSITION),
        ("PlaySoundFrontend", RVA_PLAY_SOUND_FRONTEND, ENTRY_PLAY_SOUND_FRONTEND),
        ("uiUnlockEvaluatorMission::Evaluate", RVA_MISSION_UNLOCK_EVAL, ENTRY_MISSION_UNLOCK_EVAL),
        ("GetMissionProgressionMgr", RVA_GET_PROGRESSION_MGR, ENTRY_GET_PROGRESSION_MGR),
        ("sysMemAllocator::Allocate", RVA_GAME_ALLOC, ENTRY_GAME_ALLOC),
        ("CModelRequest::Request", RVA_MODEL_REQ_REQUEST, ENTRY_MODEL_REQ_REQUEST),
        ("CModelRequest::HasLoaded", RVA_MODEL_REQ_HAS_LOADED, ENTRY_MODEL_REQ_HAS_LOADED),
        ("CModelRequest::Release", RVA_MODEL_REQ_RELEASE, ENTRY_MODEL_REQ_RELEASE),
        ("strModelRequest::Request", RVA_STR_REQ_MODEL, ENTRY_STR_REQ_MODEL),
        ("strModelRequest::IsRequested", RVA_STR_REQ_HAS_LOADED, ENTRY_STR_REQ_HAS_LOADED),
        ("strModelRequest::Release", RVA_STR_REQ_RELEASE, ENTRY_STR_REQ_RELEASE),
        ("CModelInfo::HasLoaded", RVA_MODEL_HAS_LOADED, ENTRY_MODEL_HAS_LOADED),
        ("GetModelLookEntry", RVA_GET_MODEL_LOOK_ENTRY, ENTRY_GET_MODEL_LOOK_ENTRY),
        ("HasLookLoaded", RVA_HAS_LOOK_LOADED, ENTRY_HAS_LOOK_LOADED),
        ("GetEntityPromptNameComp", RVA_GET_ENTITY_PROMPT_NAME_COMP, ENTRY_GET_ENTITY_PROMPT_NAME_COMP),
        ("AddEntityPromptNameComp", RVA_ADD_ENTITY_PROMPT_NAME_COMP, ENTRY_ADD_ENTITY_PROMPT_NAME_COMP),
        ("CPedCreateParams::Init", RVA_PED_CREATE_PARAMS_INIT, ENTRY_PED_CREATE_PARAMS_INIT),
        ("CPedFactory::CreatePedDirect", RVA_PED_CREATE_DIRECT, ENTRY_PED_CREATE_DIRECT),
        ("CPed::PostSpawnInit", RVA_PED_POST_SPAWN_INIT, ENTRY_PED_POST_SPAWN_INIT),
        ("CEntity::QueueDestroy", RVA_QUEUE_DESTROY_ENTITY, ENTRY_QUEUE_DESTROY_ENTITY),
        ("CPed::Destroy", RVA_DESTROY_PED, ENTRY_DESTROY_PED),
        ("CVehicle::Destroy", RVA_DESTROY_VEHICLE, ENTRY_DESTROY_VEHICLE),
        ("CanPedBeDeleted", RVA_CAN_PED_BE_DELETED, ENTRY_CAN_PED_BE_DELETED),
        ("IsPedDeadOrDying", RVA_IS_PED_DEAD_OR_DYING, ENTRY_IS_PED_DEAD_OR_DYING),
        ("GetPedVehicle", RVA_GET_PED_VEHICLE, ENTRY_GET_PED_VEHICLE),
        ("CVehicle::GetNumSeats", RVA_VEH_GET_NUM_SEATS, ENTRY_VEH_GET_NUM_SEATS),
        ("CVehicle::GetSeatManager", RVA_GET_SEAT_MANAGER, ENTRY_GET_SEAT_MANAGER),
        ("CSeatManager::GetPedInSeat", RVA_GET_PED_IN_SEAT, ENTRY_GET_PED_IN_SEAT),
        ("PED::GET_PED_GROUP_INDEX", RVA_GET_PED_GROUP_INDEX, ENTRY_GET_PED_GROUP_INDEX),
        ("PED::SET_GROUP_SEPARATION_RANGE", RVA_SET_GROUP_SEPARATION_RANGE, ENTRY_SET_GROUP_SEPARATION_RANGE),
        ("PED::SET_GROUP_FORMATION", RVA_SET_GROUP_FORMATION, ENTRY_SET_GROUP_FORMATION),
        ("PED::SET_PED_AS_GROUP_MEMBER", RVA_SET_PED_AS_GROUP_MEMBER, ENTRY_SET_PED_AS_GROUP_MEMBER),
        ("PED::SET_PED_NEVER_LEAVES_GROUP", RVA_SET_PED_NEVER_LEAVES_GROUP, ENTRY_SET_PED_NEVER_LEAVES_GROUP),
        ("PED::IS_PED_IN_GROUP_OF", RVA_IS_PED_IN_GROUP_OF, ENTRY_IS_PED_IN_GROUP_OF),
        ("PED::REMOVE_PED_FROM_GROUP", RVA_REMOVE_PED_FROM_GROUP, ENTRY_REMOVE_PED_FROM_GROUP),
        ("PED::SET_PED_REL_GROUP_HASH", RVA_SET_PED_REL_GROUP_HASH, ENTRY_SET_PED_REL_GROUP_HASH),
        ("PED::GET_REL_GROUP", RVA_GET_REL_GROUP, ENTRY_GET_REL_GROUP),
        ("PED::SET_PED_CONFIG_FLAG", RVA_SET_PED_CONFIG_FLAG, ENTRY_SET_PED_CONFIG_FLAG),
        ("GetPedIntelEvents", RVA_GET_PED_INTEL_EVENTS, ENTRY_GET_PED_INTEL_EVENTS),
        ("ClearPedNonTempEvents", RVA_CLEAR_PED_NON_TEMP_EVENTS, ENTRY_CLEAR_PED_NON_TEMP_EVENTS),
        ("GetPedEventBlockingComp", RVA_GET_PED_EVENT_BLOCKING_COMP, ENTRY_GET_PED_EVENT_BLOCKING_COMP),
        ("SetPedEventBlocking", RVA_SET_PED_EVENT_BLOCKING, ENTRY_SET_PED_EVENT_BLOCKING),
        ("TASK_FOLLOW_NAV_MESH_TO_COORD", RVA_TASK_FOLLOW_NAV_MESH_TO_COORD, ENTRY_TASK_FOLLOW_NAV_MESH_TO_COORD),
        ("TASK_WANDER_STANDARD", RVA_TASK_WANDER_STANDARD, ENTRY_TASK_WANDER_STANDARD),
        ("GetPedIntelligence", RVA_GET_PED_INTELLIGENCE, ENTRY_GET_PED_INTELLIGENCE),
        ("GetReqInfo", RVA_GET_REQ_INFO, ENTRY_GET_REQ_INFO),
        ("FindTaskActiveByType", RVA_FIND_TASK_ACTIVE_BY_TYPE, ENTRY_FIND_TASK_ACTIVE_BY_TYPE),
        ("TASK::GET_SCRIPT_TASK_STATUS", RVA_GET_SCRIPT_TASK_STATUS, ENTRY_GET_SCRIPT_TASK_STATUS),
        ("TASK::TASK_TURN_PED_TO_FACE_ENTITY", RVA_TASK_TURN_PED_TO_FACE_ENTITY, ENTRY_TASK_TURN_PED_TO_FACE_ENTITY),
        ("TASK_GO_STRAIGHT_TO_COORD", RVA_TASK_GO_STRAIGHT_TO_COORD, ENTRY_TASK_GO_STRAIGHT_TO_COORD),
        ("TASK_ENTER_VEHICLE", RVA_TASK_ENTER_VEHICLE, ENTRY_TASK_ENTER_VEHICLE),
        ("TASK_LEAVE_VEHICLE", RVA_TASK_LEAVE_VEHICLE, ENTRY_TASK_LEAVE_VEHICLE),
        ("PED::SET_PED_INTO_VEHICLE", RVA_SET_PED_INTO_VEHICLE, ENTRY_SET_PED_INTO_VEHICLE),
        ("SET_VEH_LOCK_FLAG", RVA_SET_VEH_LOCK_FLAG, ENTRY_SET_VEH_LOCK_FLAG),
        ("SET_VEH_EXCLUSIVE_DRIVER", RVA_SET_VEH_EXCLUSIVE_DRIVER, ENTRY_SET_VEH_EXCLUSIVE_DRIVER),
        ("SET_VEH_INDIVIDUAL_DOOR_LOCK", RVA_SET_VEH_INDIVIDUAL_DOOR_LOCK, ENTRY_SET_VEH_INDIVIDUAL_DOOR_LOCK),
        ("SET_PED_PASSENGER_OPT", RVA_SET_PED_PASSENGER_OPT, ENTRY_SET_PED_PASSENGER_OPT),
        ("TASK_VEHICLE_DRIVE_TO_COORD_TAXI", RVA_TASK_VEH_DRIVE_TO_COORD_TAXI, ENTRY_TASK_VEH_DRIVE_TO_COORD_TAXI),
        ("TASK_VEHICLE_DRIVE_TO_COORD", RVA_TASK_VEH_DRIVE_TO_COORD, ENTRY_TASK_VEH_DRIVE_TO_COORD),
        ("TASK_VEHICLE_PARK", RVA_TASK_VEH_PARK, ENTRY_TASK_VEH_PARK),
        ("TASK_VEHICLE_DRIVE_WANDER", RVA_TASK_VEH_WANDER, ENTRY_TASK_VEH_WANDER),
        ("GetCurrentScriptHandler", RVA_GET_CURRENT_SCRIPT_HANDLER, ENTRY_GET_CURRENT_SCRIPT_HANDLER),
        ("STREAMING::DOES_ANIM_DICT_EXIST", RVA_DOES_ANIM_DICT_EXIST, ENTRY_DOES_ANIM_DICT_EXIST),
        ("STREAMING::REQUEST_ANIM_DICT", RVA_REQUEST_ANIM_DICT, ENTRY_REQUEST_ANIM_DICT),
        ("STREAMING::HAS_ANIM_DICT_LOADED", RVA_HAS_ANIM_DICT_LOADED, ENTRY_HAS_ANIM_DICT_LOADED),
        ("STREAMING::REMOVE_ANIM_DICT", RVA_REMOVE_ANIM_DICT, ENTRY_REMOVE_ANIM_DICT),
        ("fwAnimManager::GetClip", RVA_GET_ANIM_CLIP, ENTRY_GET_ANIM_CLIP),
        ("TASK::TASK_SCRIPTED_ANIMATION", RVA_TASK_SCRIPTED_ANIM, ENTRY_TASK_SCRIPTED_ANIM),
        ("uiObjectives::SetObjectiveString", RVA_OBJ_SET_STRING, ENTRY_OBJ_SET_STRING),
        ("uiObjectives::ShowObjective", RVA_OBJ_SHOW, ENTRY_OBJ_SHOW),
        ("uiObjectives::HideObjective", RVA_OBJ_HIDE, ENTRY_OBJ_HIDE),
        ("uiObjectives::SetCachedObjectiveString", RVA_OBJ_SET_CACHED, ENTRY_OBJ_SET_CACHED),
        ("uiObjectives::ClearCachedObjectiveString", RVA_OBJ_CLEAR_CACHED, ENTRY_OBJ_CLEAR_CACHED),
        ("CBlipManager::GetMgr", RVA_BLIP_GET_MGR, ENTRY_BLIP_GET_MGR),
        ("CBlipManager::Create", RVA_BLIP_CREATE, ENTRY_BLIP_CREATE),
        ("CBlipManager::Destroy", RVA_BLIP_DESTROY, ENTRY_BLIP_DESTROY),
        ("CBlipManager::FromHandle", RVA_BLIP_FROM_HANDLE, ENTRY_BLIP_FROM_HANDLE),
        ("CBlip::SetSprite", RVA_BLIP_SET_SPRITE, ENTRY_BLIP_SET_SPRITE),
        ("CBlip::AddModifier", RVA_BLIP_ADD_MODIFIER, ENTRY_BLIP_ADD_MODIFIER),
        ("CBlip::SetName", RVA_BLIP_SET_NAME, ENTRY_BLIP_SET_NAME),
        ("CBlip::MakeStr", RVA_BLIP_MAKE_STR, ENTRY_BLIP_MAKE_STR),
        ("CBlip::FreeStr", RVA_BLIP_FREE_STR, ENTRY_BLIP_FREE_STR),
        ("CBlip::SetCoords", RVA_BLIP_SET_COORDS, ENTRY_BLIP_SET_COORDS),
        ("CGpsManager::SetBlip", RVA_GPS_SET_BLIP, ENTRY_GPS_SET_BLIP),
        ("MAP::SET_BLIP_ROUTE", RVA_MAP_SET_BLIP_ROUTE, ENTRY_MAP_SET_BLIP_ROUTE),
        ("CGpsManager::ClearRoute", RVA_GPS_CLEAR_ROUTE, ENTRY_GPS_CLEAR_ROUTE),
        ("CInventory::GetLocal", RVA_GET_LOCAL_INVENTORY, ENTRY_GET_LOCAL_INVENTORY),
        ("CInventory::GetPed", RVA_GET_PED_INVENTORY, ENTRY_GET_PED_INVENTORY),
        ("ItemDefMgr::Find", RVA_ITEM_DEF_MGR_FIND, ENTRY_ITEM_DEF_MGR_FIND),
        ("CInventory::GetCurrencyBalance", RVA_GET_CURRENCY_BALANCE, ENTRY_GET_CURRENCY_BALANCE),
        ("GetTotalCash", RVA_GET_TOTAL_CASH, ENTRY_GET_TOTAL_CASH),
        ("IsSpCurrencyInv", RVA_IS_SP_CURRENCY_INV, ENTRY_IS_SP_CURRENCY_INV),
        ("RefreshHudAllCash", RVA_HUD_REFRESH_ALL_CASH, ENTRY_HUD_REFRESH_ALL_CASH),
        ("HudSyncCash", RVA_HUD_SYNC_CASH, ENTRY_HUD_SYNC_CASH),
        ("CInventory::RemoveItemAutoResolve", RVA_INV_REMOVE_ITEM_AUTO, ENTRY_INV_REMOVE_ITEM_AUTO),
        ("CInventory::AddItemAutoResolve", RVA_INV_ADD_ITEM_AUTO, ENTRY_INV_ADD_ITEM_AUTO),
        ("CControlMgr::GetMainControl", RVA_GET_MAIN_CONTROL, ENTRY_GET_MAIN_CONTROL),
        // Note: `RVA_CTRL_MUTEX_LOCK` (`0x0000_4B40`) and `RVA_CTRL_MUTEX_UNLOCK` (`0x04D9_DAB0`)
        // are detoured by `undress-wardrobe`, and `0x0223_2FF0` (`CControl::Update`) is hooked by
        // VODKA/LARP's `native_actions`. We hook `0x0085_EA30` (post-control tick) independently.
        ("CControlInputMap::DisableAll", RVA_CTRL_DISABLE_ALL, ENTRY_CTRL_DISABLE_ALL),
        ("CControlInputMap::EnableInput", RVA_CTRL_ENABLE_INPUT, ENTRY_CTRL_ENABLE_INPUT),
        ("CControlInputMap::GetEntry", RVA_CTRL_GET_ENTRY, ENTRY_CTRL_GET_ENTRY),
        ("CControlInputMap::DisableInputInner", RVA_CTRL_DISABLE_INNER, ENTRY_CTRL_DISABLE_INNER),
        ("CControlInputMap::HashToInput", RVA_CTRL_HASH_TO_INPUT, ENTRY_CTRL_HASH_TO_INPUT),
    ];
    for &(name, rva, expected) in table {
        if !check_bytes(b + rva, expected) {
            return Err(format!("{name} at +{rva:#x} prologue mismatch"));
        }
    }
    SPEECH_API_VERIFIED.store(true, Ordering::Release);
    Ok(())
}

/// Resolves `CBaseModelInfo*` for a 64-bit `mm3_64` model key (e.g. `MANDY_MODEL_KEY`).
/// Resolves `(model_number, CBaseModelInfo*)` for a 64-bit `mm3_64` model key.
pub fn lookup_model(key: u64) -> Option<(u32, usize)> {
    let b = base();
    if b == 0 || key == 0 {
        return None;
    }
    unsafe {
        let buckets = u64::from(rd::<u32>(b + RVA_MAP_COUNT)?);
        if buckets == 0 {
            return None;
        }
        let bucket = b + RVA_MAP_BUCKETS + (key % buckets) as usize * BUCKET_STRIDE;
        let entries = (rd::<u32>(bucket + 4)? as usize).min(1 << 20);
        let keys = rd::<usize>(bucket + 8)?;
        let numbers = rd::<usize>(bucket + 0x18)?;
        let idx = (0..entries).find(|&i| rd::<u64>(keys + i * 8) == Some(key))?;
        let number = rd::<u32>(numbers + idx * 4)? & NO_MODEL;
        if number == NO_MODEL {
            return None;
        }
        let in_use = rd::<usize>(b + RVA_IN_USE)?;
        if (rd::<u8>(in_use + (number >> 3) as usize)? >> (number & 7)) & 1 == 0 {
            return None;
        }
        let records = rd::<usize>(b + RVA_RECORDS)?;
        let stride = rd::<u32>(b + RVA_STRIDE)? as usize;
        let record = rd::<usize>(records + number as usize * stride)?;
        (record != 0).then_some((number, record))
    }
}

/// Resolves `CBaseModelInfo*` for a 64-bit `mm3_64` model key (e.g. `MANDY_MODEL_KEY`).
pub fn lookup_model_record(key: u64) -> Option<usize> {
    lookup_model(key).map(|(_, rec)| rec)
}

/// Returns true if `ped` uses the given 64-bit `mm3_64` model key.
pub fn is_ped_model(ped: usize, key: u64) -> bool {
    let Some(rec) = lookup_model_record(key) else { return false };
    unsafe { rd::<usize>(ped + ENT_MODEL_INFO_OFF) == Some(rec) }
}

/// Returns true if `ped` is `cs_mandy`.
pub fn is_mandy_ped(ped: usize) -> bool {
    is_ped_model(ped, MANDY_MODEL_KEY)
}

/// Which playable protagonist is currently controlled by the local player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActiveProtagonist {
    Jason,
    Lucia,
}

/// Returns true if `ped` is `player_one` (Jason).
pub fn is_jason_ped(ped: usize) -> bool {
    let Some(jason_rec) = lookup_model_record(JASON_MODEL_KEY) else { return false };
    unsafe { rd::<usize>(ped + ENT_MODEL_INFO_OFF) == Some(jason_rec) }
}

/// Returns true if `ped` is `player_zero` (Lucia).
pub fn is_lucia_ped(ped: usize) -> bool {
    let Some(lucia_rec) = lookup_model_record(LUCIA_MODEL_KEY) else { return false };
    unsafe { rd::<usize>(ped + ENT_MODEL_INFO_OFF) == Some(lucia_rec) }
}

/// Identifies the active playable protagonist (`Jason` or `Lucia`), or `None` if neither is active.
pub fn active_protagonist() -> Option<ActiveProtagonist> {
    let ped = local_player_ped()?;
    if is_jason_ped(ped) {
        Some(ActiveProtagonist::Jason)
    } else if is_lucia_ped(ped) {
        Some(ActiveProtagonist::Lucia)
    } else {
        None
    }
}

/// Resolves the model table index (`model_number`) for a live `CPed*` by matching its `CBaseModelInfo*`.
pub fn ped_model_number(ped: usize) -> Option<u32> {
    let b = base();
    if b == 0 || !is_valid_ptr(ped) {
        return None;
    }
    let want_rec = unsafe { rd::<usize>(ped + ENT_MODEL_INFO_OFF)? };
    if !is_valid_ptr(want_rec) {
        return None;
    }
    if let Some((num, rec)) = lookup_model(MANDY_MODEL_KEY) {
        if rec == want_rec {
            return Some(num);
        }
    }
    if let Some((num, rec)) = lookup_model(LUCIA_MODEL_KEY) {
        if rec == want_rec {
            return Some(num);
        }
    }
    if let Some((num, rec)) = lookup_model(JASON_MODEL_KEY) {
        if rec == want_rec {
            return Some(num);
        }
    }
    unsafe {
        let records = rd::<usize>(b + RVA_RECORDS)?;
        let stride = rd::<u32>(b + RVA_STRIDE)? as usize;
        let in_use = rd::<usize>(b + RVA_IN_USE)?;
        if stride == 0 || !is_valid_ptr(records) || !is_valid_ptr(in_use) {
            return None;
        }
        // Scan active model indices up to 32,768 (game has ~12,326 models).
        for num in 0..32_768u32 {
            if (rd::<u8>(in_use + (num >> 3) as usize)? >> (num & 7)) & 1 == 0 {
                continue;
            }
            if rd::<usize>(records + (num as usize) * stride) == Some(want_rec) {
                return Some(num);
            }
        }
    }
    None
}

/// Pure lookup in the C++ clothing item store (`0x140065FB0(0, item)`): returns true once `item`'s
/// wardrobe PRD0 file has finished streaming and is safe to pass to `RVA_PUT_PIECE`.
pub fn item_def_exists(item: u32) -> bool {
    let b = base();
    if b == 0 {
        return false;
    }
    unsafe {
        let f: extern "win64" fn(u8, u32) -> usize = std::mem::transmute(b + RVA_ITEM_DEF);
        f(0, item) != 0
    }
}

/// Requests streaming of the exact nude body/genital/nipple packs required by `target_ped`'s model
/// onto `target_ped`'s `model_idx` (and source pack models) via `RVA_LOAD_LOOK` on the main-thread
/// streaming-safe window (`0x140C4CE10`).
///
/// Pack selection is intentionally targeted per character so Mandy (`is_mandy == true`) never loads
/// `packs.rpf@123e010` (whose `0x7f6cd8ad` `Base` variant overrides `@3a60010`'s `h3` normal map
/// `0x5091e86de6196bc3` with an unstreamed hash `0x40e7319fd21fc0a5`), while `@123e010` escorts
/// stream `@123e010` cleanly so their `v2`/`v4` genital variants (`0x9D90_363B` / `0xC152_FDC0`)
/// and exact skin-tone diffuses are resident.
pub fn preload_mandy_nude_files(target_ped: usize, is_mandy: bool, genitals_item: u32) {
    let b = base();
    if b == 0 {
        return;
    }
    let Some(target_num) = ped_model_number(target_ped)
        .or_else(|| lookup_model(MANDY_MODEL_KEY).map(|(n, _)| n))
        .or_else(|| lookup_model(LUCIA_MODEL_KEY).map(|(n, _)| n))
    else {
        tracing::warn!("intimacy: could not resolve target model number for nude file preload");
        return;
    };
    let need_vicki = is_mandy || genitals_item == crate::undress::ITEM_GENITALS_VICKI_TAN;
    let need_vicki_genitals = genitals_item == crate::undress::ITEM_GENITALS_VICKI_TAN;
    let need_all_tones = !is_mandy
        && matches!(
            genitals_item,
            crate::undress::ITEM_GENITALS_LIGHT_CAU
                | crate::undress::ITEM_GENITALS_DEEP_BROWN
                | crate::undress::ITEM_GENITALS_OLIVE_LATINA
                | crate::undress::ITEM_GENITALS_FAIR_ASIAN
        );
    let need_mandy_tone = is_mandy
        || genitals_item == crate::undress::ITEM_GENITALS_LIGHT_CAU
        || need_all_tones;
    unsafe {
        let default_look: extern "win64" fn(*mut u8, u32, u32) = std::mem::transmute(b + RVA_DEFAULT_LOOK);
        let load_look: extern "win64" fn(*mut u8, u32, *const u8, u8) = std::mem::transmute(b + RVA_LOAD_LOOK);

        let stream_pack = |label: &str, key: u64, max_looks: usize, also_onto_src: bool| {
            let Some((pack_num, pack_rec)) = lookup_model(key) else { return };
            let filed = rd::<u32>(pack_rec + RECORD_WARDROBE_OFF).unwrap_or(0);
            let mut count = 0usize;
            let mut first = 0u32;
            while count < max_looks {
                let mut l = [0u8; 16];
                default_look(l.as_mut_ptr(), pack_num, count as u32);
                let id = u32::from_le_bytes([l[0], l[1], l[2], l[3]]);
                let under = u32::from_le_bytes([l[4], l[5], l[6], l[7]]);
                if (filed != 0 && under != filed) || (count > 0 && id == first) {
                    break;
                }
                if count == 0 {
                    first = id;
                }
                let kept: &'static mut [u8; 16] = Box::leak(Box::new(l));
                let out_t: &'static mut [u8; 0x40] = Box::leak(Box::new([0u8; 0x40]));
                load_look(out_t.as_mut_ptr(), target_num, kept.as_ptr(), 1);
                if also_onto_src && pack_num != target_num {
                    let out_p: &'static mut [u8; 0x40] = Box::leak(Box::new([0u8; 0x40]));
                    load_look(out_p.as_mut_ptr(), pack_num, kept.as_ptr(), 1);
                }
                count += 1;
            }
            tracing::info!(
                "intimacy: requested {label} ({count} looks) stream onto pack={pack_num} & target={target_num}"
            );
        };

        // 1) Lucia's looks on BOTH `lucia_num` and `target_num`: streams shared `bodygenitalsgen_fr1_008`
        //    mesh + normal map (`h3=0x5091e86de6196bc3`) + pubic hair `0x1058_a252`.
        if let Some((lucia_num, _)) = lookup_model(LUCIA_MODEL_KEY) {
            for idx in 0..4u32 {
                let mut look = [0u8; 16];
                default_look(look.as_mut_ptr(), lucia_num, idx);
                let kept: &'static mut [u8; 16] = Box::leak(Box::new(look));
                let out_l: &'static mut [u8; 0x40] = Box::leak(Box::new([0u8; 0x40]));
                load_look(out_l.as_mut_ptr(), lucia_num, kept.as_ptr(), 1);
                if target_num != lucia_num {
                    let out_t: &'static mut [u8; 0x40] = Box::leak(Box::new([0u8; 0x40]));
                    load_look(out_t.as_mut_ptr(), target_num, kept.as_ptr(), 1);
                }
            }
            tracing::info!("intimacy: requested Lucia fr1 nude pieces stream onto lucia={lucia_num} & target={target_num}");
        }

        // 2) Vicki's chest/stage pack (for Vicki + fallback areolas/nipples).
        if need_vicki {
            stream_pack("Vicki chest pack (packs.rpf@3c74010)", VICKI_MODEL_KEY, 128, false);
        }

        // 3) Mandy's own looks (bikini pieces `0x662d_9bf7` + `0x191c_995c` when cycling Mandy outfits).
        if is_mandy {
            stream_pack("Mandy bikini pack (packs.rpf@387e010)", MANDY_MODEL_KEY, 32, true);
        }

        // 4) Mandy-tone nude pack (`packs.rpf@3a60010`, `0x768f_20fb` nipples + `0x1ee1_efb2` Base):
        //    loaded BEFORE `@123e010` so `0x7f6cd8ad` `Base` keeps `h3=0x5091e86de6196bc3` if the
        //    C++ item store preserves first-registered entries.
        if need_mandy_tone {
            stream_pack("Mandy-tone nude pack (packs.rpf@3a60010)", MANDY_TONE_MODEL_KEY, 64, true);
        }

        // 5) Universal 4-skin-tone `fr1` nude pack (`packs.rpf@123e010`) — ONLY for non-Mandy escorts,
        //    so its 16 full-nude looks stream `v2`/`v3`/`v4` genitals (`0x1ee1_efb2`, `0xcda1_a082`,
        //    `0x2b55_a578`, `0xf4e0_c036`) cleanly onto `target_num`.
        if need_all_tones {
            stream_pack("all-tones fr1 (packs.rpf@123e010)", ALL_TONES_NUDE_MODEL_KEY, 16, true);
        }

        // 6) Vicki's bespoke tanned genitals (`packs.rpf@42a1010`, `0x0d0f_4c0d` Base).
        if need_vicki_genitals {
            stream_pack("Vicki-tan genitals (packs.rpf@42a1010)", VICKI_GENITALS_MODEL_KEY, 16, true);
        }
    }
}

/// Streams the skin-tone-matched named `mr1` male nude pack (`cs_naked_john` / `cs_boobie_ike` /
/// `cs_omar_dawoud` / `cs_bert`, all inheriting shared `0xDC0F_0754` `bodygenitalsgen_mr1_000`
/// mesh + `MH_C_Penis*` bones + exact skin-tone diffuse textures) onto `target_ped` from the
/// streaming-safe `RVA_EVERY_FRAME_STREAM` tick (`0x140C4CE10`).
///
/// Uses `flags = 0x22` (matching `CPedFactory::CreatePedDirect`) on the first 8 looks (covering
/// `cs_boobie_ike`'s look #3 holding `0x557E_EA34`, plus John/Omar/Bert nude looks) so GTA 6
/// keeps the skin-tone diffuse resident in VRAM instead of evicting it to flat white mid-scene,
/// and intentionally does NOT stream Jason's Caucasian looks onto non-Jason male NPCs.
pub fn preload_male_nude_files(target_ped: usize, genitals_item: u32) {
    let b = base();
    if b == 0 {
        return;
    }
    let Some(target_num) = ped_model_number(target_ped) else {
        tracing::warn!("intimacy: could not resolve target model number for male nude file preload");
        return;
    };
    unsafe {
        let default_look: extern "win64" fn(*mut u8, u32, u32) = std::mem::transmute(b + RVA_DEFAULT_LOOK);
        let load_look: extern "win64" fn(*mut u8, u32, *const u8, u8) = std::mem::transmute(b + RVA_LOAD_LOOK);

        let stream_pack = |label: &str, key: u64, max_looks: usize, also_onto_src: bool| {
            let Some((pack_num, pack_rec)) = lookup_model(key) else { return };
            let filed = rd::<u32>(pack_rec + RECORD_WARDROBE_OFF).unwrap_or(0);
            let mut count = 0usize;
            let mut first = 0u32;
            while count < max_looks {
                let mut l = [0u8; 16];
                default_look(l.as_mut_ptr(), pack_num, count as u32);
                let id = u32::from_le_bytes([l[0], l[1], l[2], l[3]]);
                let under = u32::from_le_bytes([l[4], l[5], l[6], l[7]]);
                if (filed != 0 && under != filed) || (count > 0 && id == first) {
                    break;
                }
                if count == 0 {
                    first = id;
                }
                let flags: u8 = if count < 8 { 0x22 } else { 1 };
                let kept: &'static mut [u8; 16] = Box::leak(Box::new(l));
                let out_t: &'static mut [u8; 0x40] = Box::leak(Box::new([0u8; 0x40]));
                load_look(out_t.as_mut_ptr(), target_num, kept.as_ptr(), flags);
                if also_onto_src && pack_num != target_num {
                    let out_p: &'static mut [u8; 0x40] = Box::leak(Box::new([0u8; 0x40]));
                    load_look(out_p.as_mut_ptr(), pack_num, kept.as_ptr(), flags);
                }
                count += 1;
            }
            tracing::info!(
                "intimacy: requested {label} ({count} looks, pin<=8) stream onto pack={pack_num} & target={target_num}"
            );
        };

        // Stream ONLY the matched skin-tone `0xDC0F_0754` male genital leaf pack onto `target_num`.
        let (label, key, max_looks) = match genitals_item {
            crate::undress::ITEM_MALE_GENITALS_BLK => ("Boobie-tone mr1 genitals (packs.rpf@3231010)", MALE_GEN_BLK_MODEL_KEY, 18),
            crate::undress::ITEM_MALE_GENITALS_TAN => ("Omar-tone mr1 genitals (packs.rpf@39b3010)", MALE_GEN_TAN_MODEL_KEY, 12),
            crate::undress::ITEM_MALE_GENITALS_FAIR => ("Bert-tone mr1 genitals (packs.rpf@31e0010)", MALE_GEN_FAIR_MODEL_KEY, 8),
            _ => ("NakedJohn-tone mr1 genitals (packs.rpf@3947010)", MALE_GEN_CAU_MODEL_KEY, 8),
        };
        stream_pack(label, key, max_looks, true);
    }
}

/// Current local player `CPed*`, or `None` during load/switch.
pub fn local_player_ped() -> Option<usize> {
    let b = base();
    if b == 0 {
        return None;
    }
    let p = unsafe { rd::<usize>(b + RVA_PLAYER_PED)? };
    is_valid_ptr(p).then_some(p)
}

/// Unpacks a `CPed*`'s world position.
pub fn entity_world_pos(ent: usize) -> Option<Vec3> {
    let raw = unsafe { rd::<[u32; 4]>(ent + ENT_POS_OFF)? };
    Some(unpack_world_pos(raw))
}

/// Reads an entity's generation-stamped 32-bit pool handle (`[ent + 0x9C]`), or `None` if invalid/zero.
pub fn entity_handle(ent: usize) -> Option<u32> {
    if !is_valid_ptr(ent) {
        return None;
    }
    let h = unsafe { rd::<u32>(ent + ENT_HANDLE_OFF)? };
    (h != 0).then_some(h)
}

/// Reads a `CPed*`'s forward heading (yaw in radians, matching `atan2(right.y, forward.y)`).
pub fn entity_yaw(ent: usize) -> f32 {
    unsafe {
        let ry = rd::<f32>(ent + ENT_RIGHT_OFF + 4).unwrap_or(0.0);
        let fy = rd::<f32>(ent + ENT_FWD_OFF + 4).unwrap_or(1.0);
        ry.atan2(fy)
    }
}

/// Walks the verified ped pool (`0x14ABB6918`, `helper-C.md` §1.2) and invokes `f(ped, pos, model_record)`
/// for every live ped (excluding `skip_ped`).
pub fn for_each_live_ped<F: FnMut(usize, Vec3, usize)>(skip_ped: usize, mut f: F) {
    let b = base();
    if b == 0 {
        return;
    }
    unsafe {
        let Some(pool) = rd::<usize>(b + RVA_PED_POOL) else { return };
        if !is_valid_ptr(pool) {
            return;
        }
        let Some(items) = rd::<usize>(pool) else { return };
        let Some(stride) = rd::<u32>(pool + 8) else { return };
        let Some(count) = rd::<u32>(pool + 0x0C) else { return };
        let Some(gen_ptr) = rd::<usize>(pool + 0x28) else { return };
        let Some(mask) = rd::<u32>(pool + 0x30) else { return };
        if !is_valid_ptr(items) || !is_valid_ptr(gen_ptr) || stride == 0 || count > 2048 {
            return;
        }
        for i in 0..(count as usize) {
            let Some(g) = rd::<u32>(gen_ptr + i * 4) else { break };
            if (mask & !g) != 0 {
                continue;
            }
            let ped = items + i * (stride as usize);
            if ped == skip_ped || !is_valid_ptr(ped) {
                continue;
            }
            if rd::<u8>(ped + ENT_KIND_OFF) != Some(3) {
                continue;
            }
            let Some(pos) = entity_world_pos(ped) else { continue };
            let model_rec = rd::<usize>(ped + ENT_MODEL_INFO_OFF).unwrap_or(0);
            f(ped, pos, model_rec);
        }
    }
}

/// Checks whether a previously captured `CPed*` pointer is still live in the ped pool.
pub fn is_ped_live(ped: usize) -> bool {
    let b = base();
    if b == 0 || !is_valid_ptr(ped) {
        return false;
    }
    unsafe {
        let Some(pool) = rd::<usize>(b + RVA_PED_POOL) else { return false };
        let (Some(items), Some(stride), Some(count), Some(gen_ptr), Some(mask)) = (
            rd::<usize>(pool),
            rd::<u32>(pool + 8),
            rd::<u32>(pool + 0x0C),
            rd::<usize>(pool + 0x28),
            rd::<u32>(pool + 0x30),
        ) else {
            return false;
        };
        if !is_valid_ptr(items) || stride == 0 || ped < items {
            return false;
        }
        let off = ped - items;
        if off % (stride as usize) != 0 {
            return false;
        }
        let idx = off / (stride as usize);
        if idx >= (count as usize) {
            return false;
        }
        let Some(g) = rd::<u32>(gen_ptr + idx * 4) else { return false };
        (mask & !g) == 0 && rd::<u8>(ped + ENT_KIND_OFF) == Some(3)
    }
}

/// Diagnostic stats returned by `for_each_live_object`.
#[derive(Clone, Copy, Debug, Default)]
pub struct ObjectPoolStats {
    pub pool: usize,
    pub stride: u32,
    pub count: u32,
    pub live: usize,
}

/// Walks the verified `CObjectPool` (`0x14ABBE2E8`, `joaat("Object")`, stride `0x110`, `[obj + 0x30] == 4`)
/// and invokes `f(obj, pos)` for every live dynamic `CObject` prop.
/// Note: `fwBasePool::Init` (`0x1416CBEF4`) uses mask `0x1FFFF` (up to 131,071 slots).
pub fn for_each_live_object<F: FnMut(usize, Vec3)>(mut f: F) -> ObjectPoolStats {
    let mut stats = ObjectPoolStats::default();
    let b = base();
    if b == 0 {
        return stats;
    }
    unsafe {
        let Some(pool) = rd::<usize>(b + RVA_OBJECT_POOL) else { return stats };
        stats.pool = pool;
        if !is_valid_ptr(pool) {
            return stats;
        }
        let Some(items) = rd::<usize>(pool) else { return stats };
        let Some(stride) = rd::<u32>(pool + 8) else { return stats };
        let Some(count) = rd::<u32>(pool + 0x0C) else { return stats };
        let Some(gen_ptr) = rd::<usize>(pool + 0x28) else { return stats };
        let Some(mask) = rd::<u32>(pool + 0x30) else { return stats };
        stats.stride = stride;
        stats.count = count;
        if !is_valid_ptr(items) || !is_valid_ptr(gen_ptr) || stride == 0 || count > 0x20000 {
            return stats;
        }
        for i in 0..(count as usize) {
            let Some(g) = rd::<u32>(gen_ptr + i * 4) else { break };
            if (mask & !g) != 0 {
                continue;
            }
            let obj = items + i * (stride as usize);
            if !is_valid_ptr(obj) {
                continue;
            }
            if rd::<u8>(obj + ENT_KIND_OFF) != Some(4) {
                continue;
            }
            stats.live += 1;
            let Some(pos) = entity_world_pos(obj) else { continue };
            f(obj, pos);
        }
    }
    stats
}

/// Returns true if a live `CEntity*` has `IS_VISIBLE` (`[ent + 0x34] & 1`) set.
#[inline]
pub fn entity_is_visible(ent: usize) -> bool {
    if !is_valid_ptr(ent) {
        return false;
    }
    unsafe { (rd::<u32>(ent + ENT_FLAGS_OFF).unwrap_or(0) & 1) != 0 }
}

/// Reads an entity's full world orientation basis `(right, fwd, up, pos)` from `+0x40..+0x7C`.
pub fn entity_basis_and_pos(ent: usize) -> Option<(Vec3, Vec3, Vec3, Vec3)> {
    let pos = entity_world_pos(ent)?;
    unsafe {
        let r = rd::<[f32; 3]>(ent + ENT_RIGHT_OFF)?;
        let f = rd::<[f32; 3]>(ent + ENT_FWD_OFF)?;
        let u = rd::<[f32; 3]>(ent + ENT_UP_OFF)?;
        let right = Vec3::new(r[0], r[1], r[2]);
        let fwd = Vec3::new(f[0], f[1], f[2]);
        let up = Vec3::new(u[0], u[1], u[2]);
        let ok = right.x.is_finite()
            && right.y.is_finite()
            && right.z.is_finite()
            && fwd.x.is_finite()
            && fwd.y.is_finite()
            && fwd.z.is_finite()
            && up.x.is_finite()
            && up.y.is_finite()
            && up.z.is_finite()
            && right.len_sq() > 0.25
            && fwd.len_sq() > 0.25
            && up.len_sq() > 0.25;
        ok.then_some((right, fwd, up, pos))
    }
}

/// Reads a live entity's `(key64, bb_min, bb_max)` directly from its `CBaseModelInfo*` (`[ent + 0x20]`).
pub fn entity_model_key64_and_aabb(ent: usize) -> Option<(u64, Vec3, Vec3)> {
    if !is_valid_ptr(ent) {
        return None;
    }
    unsafe {
        let mi = rd::<usize>(ent + ENT_MODEL_INFO_OFF)?;
        if !is_valid_ptr(mi) {
            return None;
        }
        let key64 = rd::<u64>(mi + MI_KEY64_OFF)?;
        if key64 == 0 {
            return None;
        }
        let bmin = rd::<[f32; 3]>(mi + MI_BB_MIN_OFF)?;
        let bmax = rd::<[f32; 3]>(mi + MI_BB_MAX_OFF)?;
        let min = Vec3::new(bmin[0], bmin[1], bmin[2]);
        let max = Vec3::new(bmax[0], bmax[1], bmax[2]);
        let valid = min.x.is_finite()
            && min.y.is_finite()
            && min.z.is_finite()
            && max.x.is_finite()
            && max.y.is_finite()
            && max.z.is_finite()
            && max.x > min.x
            && max.y > min.y
            && max.z > min.z;
        valid.then_some((key64, min, max))
    }
}

/// Walks the verified `CBuildingPool` (`0x14A9EC938`, `joaat("Building")`, stride `0xE0`, `[bldg + 0x30] == 1`)
/// and invokes `f(bldg, pos)` for every live static `CBuilding` entity (including interior MLO furniture).
pub fn for_each_live_building<F: FnMut(usize, Vec3)>(mut f: F) -> ObjectPoolStats {
    let mut stats = ObjectPoolStats::default();
    let b = base();
    if b == 0 {
        return stats;
    }
    unsafe {
        let Some(pool) = rd::<usize>(b + RVA_BUILDING_POOL) else { return stats };
        stats.pool = pool;
        if !is_valid_ptr(pool) {
            return stats;
        }
        let Some(items) = rd::<usize>(pool) else { return stats };
        let Some(stride) = rd::<u32>(pool + 8) else { return stats };
        let Some(count) = rd::<u32>(pool + 0x0C) else { return stats };
        let Some(gen_ptr) = rd::<usize>(pool + 0x28) else { return stats };
        let Some(mask) = rd::<u32>(pool + 0x30) else { return stats };
        stats.stride = stride;
        stats.count = count;
        if !is_valid_ptr(items) || !is_valid_ptr(gen_ptr) || stride == 0 || count > 0x20000 {
            return stats;
        }
        for i in 0..(count as usize) {
            let Some(g) = rd::<u32>(gen_ptr + i * 4) else { break };
            if (mask & !g) != 0 {
                continue;
            }
            let bldg = items + i * (stride as usize);
            if !is_valid_ptr(bldg) {
                continue;
            }
            if rd::<u8>(bldg + ENT_KIND_OFF) != Some(1) {
                continue;
            }
            stats.live += 1;
            let Some(pos) = entity_world_pos(bldg) else { continue };
            f(bldg, pos);
        }
    }
    stats
}

/// Walks the verified `CVehiclePool` (`0x14ABBE8C8`, `[veh + 0x30] == 2`, same `fwBasePool` layout)
/// and invokes `f(veh, pos)` for every live `CVehicle`.
pub fn for_each_live_vehicle<F: FnMut(usize, Vec3)>(mut f: F) {
    let b = base();
    if b == 0 {
        return;
    }
    unsafe {
        let Some(pool) = rd::<usize>(b + RVA_VEHICLE_POOL) else { return };
        if !is_valid_ptr(pool) {
            return;
        }
        let Some(items) = rd::<usize>(pool) else { return };
        let Some(stride) = rd::<u32>(pool + 8) else { return };
        let Some(count) = rd::<u32>(pool + 0x0C) else { return };
        let Some(gen_ptr) = rd::<usize>(pool + 0x28) else { return };
        let Some(mask) = rd::<u32>(pool + 0x30) else { return };
        if !is_valid_ptr(items) || !is_valid_ptr(gen_ptr) || stride == 0 || count > 2048 {
            return;
        }
        for i in 0..(count as usize) {
            let Some(g) = rd::<u32>(gen_ptr + i * 4) else { break };
            if (mask & !g) != 0 {
                continue;
            }
            let veh = items + i * (stride as usize);
            if !is_valid_ptr(veh) {
                continue;
            }
            if rd::<u8>(veh + ENT_KIND_OFF) != Some(2) {
                continue;
            }
            let Some(pos) = entity_world_pos(veh) else { continue };
            f(veh, pos);
        }
    }
}

/// Returns the exact real seat count of a live `CVehicle*` (`CVehicle::GetNumSeats` `0x1450E1770`,
/// reading `[CVehicleModelInfo + 0x83C]`: e.g. `2` for a 2-door coupe or single-cab pickup,
/// `4` for a 4-door sedan / SUV / crew-cab pickup). Pure read-only lookup, safe on any thread.
pub fn vehicle_num_seats(veh: usize) -> Option<u32> {
    let b = base();
    if b == 0 || !is_vehicle_live(veh) {
        return None;
    }
    if !check_bytes(b + RVA_VEH_GET_NUM_SEATS, ENTRY_VEH_GET_NUM_SEATS) {
        return None;
    }
    let f: unsafe extern "system" fn(usize) -> u32 =
        unsafe { std::mem::transmute(b + RVA_VEH_GET_NUM_SEATS) };
    Some(unsafe { f(veh) })
}

/// Checks whether a previously captured `CVehicle*` pointer is still live in `CVehiclePool` (`0x14ABBE8C8`).
pub fn is_vehicle_live(veh: usize) -> bool {
    let b = base();
    if b == 0 || !is_valid_ptr(veh) {
        return false;
    }
    unsafe {
        let Some(pool) = rd::<usize>(b + RVA_VEHICLE_POOL) else { return false };
        let (Some(items), Some(stride), Some(count), Some(gen_ptr), Some(mask)) = (
            rd::<usize>(pool),
            rd::<u32>(pool + 8),
            rd::<u32>(pool + 0x0C),
            rd::<usize>(pool + 0x28),
            rd::<u32>(pool + 0x30),
        ) else {
            return false;
        };
        if !is_valid_ptr(items) || stride == 0 || veh < items {
            return false;
        }
        let off = veh - items;
        if off % (stride as usize) != 0 {
            return false;
        }
        let idx = off / (stride as usize);
        if idx >= (count as usize) {
            return false;
        }
        let Some(g) = rd::<u32>(gen_ptr + idx * 4) else { return false };
        (mask & !g) == 0 && rd::<u8>(veh + ENT_KIND_OFF) == Some(2)
    }
}

/// Checks whether a previously captured `CObject*` pointer is still live in `CObjectPool` (`0x14ABBE2E8`).
pub fn is_object_live(obj: usize) -> bool {
    let b = base();
    if b == 0 || !is_valid_ptr(obj) {
        return false;
    }
    unsafe {
        let Some(pool) = rd::<usize>(b + RVA_OBJECT_POOL) else { return false };
        let (Some(items), Some(stride), Some(count), Some(gen_ptr), Some(mask)) = (
            rd::<usize>(pool),
            rd::<u32>(pool + 8),
            rd::<u32>(pool + 0x0C),
            rd::<usize>(pool + 0x28),
            rd::<u32>(pool + 0x30),
        ) else {
            return false;
        };
        if !is_valid_ptr(items) || stride == 0 || obj < items {
            return false;
        }
        let off = obj - items;
        if off % (stride as usize) != 0 {
            return false;
        }
        let idx = off / (stride as usize);
        if idx >= (count as usize) {
            return false;
        }
        let Some(g) = rd::<u32>(gen_ptr + idx * 4) else { return false };
        (mask & !g) == 0 && rd::<u8>(obj + ENT_KIND_OFF) == Some(4)
    }
}

/// Finds Mandy (`cs_mandy`) within `max_dist` meters of `origin`.
pub fn find_mandy_near(player: usize, origin: Vec3, max_dist: f32) -> Option<(usize, Vec3)> {
    let mandy_rec = lookup_model_record(MANDY_MODEL_KEY)?;
    let mut best: Option<(usize, Vec3, f32)> = None;
    for_each_live_ped(player, |ped, pos, rec| {
        if rec == mandy_rec {
            let d = pos.dist(origin);
            if d <= max_dist && best.map_or(true, |b| d < b.2) {
                best = Some((ped, pos, d));
            }
        }
    });
    best.map(|(p, pos, _)| (p, pos))
}

/// Finds the nearest live non-player ped within `max_dist` meters of `origin` (for debug/replay hotkey).
pub fn find_nearest_ped(player: usize, origin: Vec3, max_dist: f32) -> Option<(usize, Vec3)> {
    let mut best: Option<(usize, Vec3, f32)> = None;
    for_each_live_ped(player, |ped, pos, _| {
        let d = pos.dist(origin);
        if d <= max_dist && best.map_or(true, |b| d < b.2) {
            best = Some((ped, pos, d));
        }
    });
    best.map(|(p, pos, _)| (p, pos))
}

/// Calls `GetEntitySkeleton(ent) -> crSkeleton*` (`0x144E258A0`).
pub fn entity_skeleton(ent: usize) -> Option<usize> {
    let b = base();
    if b == 0 || !is_valid_ptr(ent) {
        return None;
    }
    let f: unsafe extern "C" fn(usize) -> usize = unsafe { std::mem::transmute(b + RVA_GET_ENTITY_SKELETON) };
    let skel = unsafe { f(ent) };
    is_valid_ptr(skel).then_some(skel)
}

/// Calls `crSkeleton::GetBoneIndexFromTag(skel, tag, &mut out) -> bool` (`0x1400746E0`).
pub fn bone_index_from_tag(skel: usize, tag: u32) -> Option<i32> {
    let b = base();
    if b == 0 || !is_valid_ptr(skel) {
        return None;
    }
    let f: unsafe extern "C" fn(usize, u32, *mut i32) -> u8 =
        unsafe { std::mem::transmute(b + RVA_GET_BONE_IDX_FROM_TAG) };
    let mut idx = -1i32;
    let ok = unsafe { f(skel, tag, &mut idx) };
    (ok != 0 && idx >= 0).then_some(idx)
}

/// Calls `GetEntityBonePosition(ent, tag, &mut out) -> u8` (`0x140AAA700`).
pub fn entity_bone_world_pos(ent: usize, tag: u32) -> Option<Vec3> {
    let b = base();
    if b == 0 || !is_valid_ptr(ent) {
        return None;
    }
    #[repr(align(16))]
    struct Aligned4([f32; 4]);
    let mut out = Aligned4([0.0; 4]);
    let f: unsafe extern "C" fn(usize, u32, *mut [f32; 4]) -> u8 =
        unsafe { std::mem::transmute(b + RVA_GET_ENTITY_BONE_POS) };
    let ok = unsafe { f(ent, tag, &mut out.0) };
    (ok != 0).then_some(Vec3::new(out.0[0], out.0[1], out.0[2]))
}

#[repr(C, align(16))]
#[derive(Clone, Copy, Default)]
pub struct EntityRef16(pub [u64; 2]);

/// Converts a live `CPed*` into its 16-byte script `EntityRef16` (`0x1402A6520`, mode = 2).
/// Caller must run on the script thread while holding `RVA_NATIVES_LOCK`.
pub unsafe fn entity_to_ref16_locked(ped: usize) -> Option<EntityRef16> {
    let b = base();
    if b == 0 || !is_ped_live(ped) {
        return None;
    }
    let mut r = EntityRef16::default();
    let f: unsafe extern "system" fn(usize, *mut EntityRef16, u32) =
        unsafe { std::mem::transmute(b + RVA_ENTITY_TO_REF16) };
    unsafe { f(ped, &mut r, 2) };
    (r.0[0] != 0 || r.0[1] != 0).then_some(r)
}

/// Immediately flushes primary, secondary, and locomotion tasks on `ped` (`CLEAR_PED_TASKS_IMMEDIATELY` `0x144AA4B50`).
pub unsafe fn clear_ped_tasks_immediately_locked(ped: usize) {
    let b = base();
    if b == 0 {
        return;
    }
    let Some(r) = (unsafe { entity_to_ref16_locked(ped) }) else { return };
    let f: unsafe extern "system" fn(*const EntityRef16) =
        unsafe { std::mem::transmute(b + RVA_CLEAR_PED_TASKS_IMM) };
    unsafe { f(&r) };
}

/// Clears `CPed*`'s active primary/secondary/scripted task tree via GTA 6's real
/// `TASK::CLEAR_PED_TASKS` (`0x044F_75D0`, wrapper `0x1444BD4D0`). Must hold `RVA_NATIVES_LOCK`.
pub unsafe fn clear_ped_tasks_real_locked(ped: usize) -> bool {
    let b = base();
    if b == 0 || !is_ped_live(ped) {
        return false;
    }
    let f: unsafe extern "win64" fn(usize) =
        unsafe { std::mem::transmute(b + RVA_CLEAR_PED_TASKS) };
    unsafe { f(ped) };
    true
}

/// Immediately flushes `CPed*`'s active `CTaskScriptedAnimation` / primary task tree and resets
/// locomotion back to idle via GTA 6's real `TASK::CLEAR_PED_TASKS_IMMEDIATELY` (`0x01C9_7670`,
/// wrapper `0x1444BD5C0` -> `0x141C97B40` + `MOTIONSTATE_IDLE`). Must hold `RVA_NATIVES_LOCK`.
pub unsafe fn clear_ped_tasks_immediately_real_locked(ped: usize, force_idle_motion: bool) -> bool {
    let b = base();
    if b == 0 || !is_ped_live(ped) {
        return false;
    }
    let Some(r) = (unsafe { entity_to_ref16_locked(ped) }) else {
        return false;
    };
    let f: unsafe extern "win64" fn(*const EntityRef16, u8, u8) =
        unsafe { std::mem::transmute(b + RVA_CLEAR_PED_TASKS_IMM_REAL) };
    unsafe { f(&r, 0, u8::from(force_idle_motion)) };
    true
}

/// Cleanly stops a running `TASK_SCRIPTED_ANIMATION` matching `(dict_hash, clip_hash)` on `ped`
/// via GTA 6's real `TASK::STOP_ANIM_TASK` (`0x044E_C5A0`). Must hold `RVA_NATIVES_LOCK`.
pub unsafe fn stop_anim_task_locked(ped: usize, dict_hash: u32, clip_hash: u32, blend_out_delta: f32) -> bool {
    let b = base();
    if b == 0 || !is_ped_live(ped) || dict_hash == 0 || clip_hash == 0 {
        return false;
    }
    let Some(r) = (unsafe { entity_to_ref16_locked(ped) }) else {
        return false;
    };
    let f: unsafe extern "win64" fn(*const EntityRef16, u32, u32, f32) =
        unsafe { std::mem::transmute(b + RVA_STOP_ANIM_TASK) };
    unsafe { f(&r, dict_hash, clip_hash, blend_out_delta) };
    true
}

/// Freezes or unfreezes `ped`'s physics collider (`FREEZE_ENTITY_POSITION` `0x143C32630`).
pub unsafe fn freeze_entity_locked(ped: usize, freeze: bool) {
    let b = base();
    if b == 0 {
        return;
    }
    let Some(r) = (unsafe { entity_to_ref16_locked(ped) }) else { return };
    let f: unsafe extern "system" fn(*const EntityRef16, u8) =
        unsafe { std::mem::transmute(b + RVA_FREEZE_ENTITY) };
    unsafe { f(&r, u8::from(freeze)) };
}

/// Freezes or unfreezes a live `CVehicle*` (`EntityPtrToRef16` `0x1402A6520` + `FREEZE_ENTITY_POSITION` `0x143C32630`,
/// verified to handle `entity_kind == 2` at `0x143C32686`/`0x143C32762`).
/// Caller must run on the main script thread (`tid == 0`) while holding `RVA_NATIVES_LOCK`.
pub unsafe fn freeze_vehicle_locked(veh: usize, freeze: bool) {
    let b = base();
    if b == 0 || !is_vehicle_live(veh) {
        return;
    }
    let mut r = EntityRef16::default();
    let to_ref: unsafe extern "system" fn(usize, *mut EntityRef16, u32) =
        unsafe { std::mem::transmute(b + RVA_ENTITY_TO_REF16) };
    unsafe { to_ref(veh, &mut r, 2) };
    if r.0[0] == 0 && r.0[1] == 0 {
        return;
    }
    let f: unsafe extern "system" fn(*const EntityRef16, u8) =
        unsafe { std::mem::transmute(b + RVA_FREEZE_ENTITY) };
    unsafe { f(&r, u8::from(freeze)) };
}

/// Synchronous native GTA 6 physics raycast (`0x144B9C030` / `0x14141ABE0` -> `0x140411760`).
/// Casts a segment from `start` to `end` against live `PHLEVEL` geometry matching `include_flags`
/// (`WORLD_PROBE_FLAGS_MAP = 0x4` or `WORLD_PROBE_FLAGS_MAP_AND_PROPS = 0x2084`) and returns
/// the first hit world position `(x, y, z)` if struck.
pub fn probe_world_ray(start: Vec3, end: Vec3, include_flags: u64) -> Option<Vec3> {
    let b = base();
    if b == 0
        || !start.x.is_finite()
        || !start.y.is_finite()
        || !start.z.is_finite()
        || !end.x.is_finite()
        || !end.y.is_finite()
        || !end.z.is_finite()
    {
        return None;
    }
    #[repr(C, align(16))]
    struct ProbeDesc([u8; 0x520]);
    #[repr(C, align(16))]
    struct ProbeHit([u8; 0x40]);
    #[repr(C, align(16))]
    struct AlignedVec4([f32; 4]);

    let mut desc = ProbeDesc([0u8; 0x520]);
    let mut hit = ProbeHit([0u8; 0x40]);
    let s4 = AlignedVec4([start.x, start.y, start.z, 0.0]);
    let e4 = AlignedVec4([end.x, end.y, end.z, 0.0]);

    let ctor: unsafe extern "win64" fn(*mut u8) = unsafe { std::mem::transmute(b + RVA_WORLD_PROBE_CTOR) };
    let get_probe: unsafe extern "win64" fn(*mut u8) -> *mut u8 =
        unsafe { std::mem::transmute(b + RVA_WORLD_PROBE_GET) };
    let set_se: unsafe extern "win64" fn(*mut u8, *const AlignedVec4, *const AlignedVec4) =
        unsafe { std::mem::transmute(b + RVA_WORLD_PROBE_SET_SE) };
    let set_res: unsafe extern "win64" fn(*mut u8, *mut u8, u32, u32) =
        unsafe { std::mem::transmute(b + RVA_WORLD_PROBE_SET_RES) };
    let submit: unsafe extern "win64" fn(*mut u8, u64, u64, u64) -> i32 =
        unsafe { std::mem::transmute(b + RVA_WORLD_PROBE_SUBMIT) };

    unsafe {
        // Exact `phIntersection` sentinel init verified at `0x144B9C0A7..0x144B9C0C0`:
        // `[hit+0x00..0x20] = 0`, `[hit+0x20] = 0xFFFFFFFF_00000000`, `[hit+0x28] = 0xFFFF`.
        std::ptr::write_unaligned(hit.0.as_mut_ptr().add(0x20) as *mut u64, 0xFFFF_FFFF_0000_0000u64);
        std::ptr::write_unaligned(hit.0.as_mut_ptr().add(0x28) as *mut u16, 0xFFFFu16);

        ctor(desc.0.as_mut_ptr());
        let probe = get_probe(desc.0.as_mut_ptr());
        set_se(probe, &s4, &e4);
        set_res(probe, hit.0.as_mut_ptr(), 1, 0);
        let hits = submit(desc.0.as_mut_ptr(), include_flags, WORLD_PROBE_TYPE_FLAGS, 0);
        if hits == 0 {
            return None;
        }
        let hx = std::ptr::read_unaligned(hit.0.as_ptr() as *const f32);
        let hy = std::ptr::read_unaligned(hit.0.as_ptr().add(4) as *const f32);
        let hz = std::ptr::read_unaligned(hit.0.as_ptr().add(8) as *const f32);
        if hx.is_finite() && hy.is_finite() && hz.is_finite() {
            Some(Vec3::new(hx, hy, hz))
        } else {
            None
        }
    }
}

/// Probes vertically downward from `(x, y, ref_standing_z + 0.30)` to `ref_standing_z - 1.75`
/// against GTA 6's physical floor & furniture surfaces (`0x2084`, fallback `0x4`) to find the
/// exact physical surface Z underneath the actors (floor, deck, bed mattress, couch cushion).
pub fn probe_surface_z(x: f32, y: f32, ref_standing_z: f32) -> Option<f32> {
    let start = Vec3::new(x, y, ref_standing_z + 0.30);
    let end = Vec3::new(x, y, ref_standing_z - 1.75);
    let hit = probe_world_ray(start, end, WORLD_PROBE_FLAGS_MAP_AND_PROPS)
        .or_else(|| probe_world_ray(start, end, WORLD_PROBE_FLAGS_MAP))?;
    // Sanity window: standing ped center is ~0.95 m above floor, so any real floor/bed surface
    // under the ped lies within `[ref_standing_z - 1.65, ref_standing_z + 0.25]`.
    if hit.z >= ref_standing_z - 1.65 && hit.z <= ref_standing_z + 0.25 {
        Some(hit.z)
    } else {
        None
    }
}

/// Calls native `GetInteriorAtCoords(const Vec4*) -> i32` (`0x14196E550`).
/// Returns `0` when exterior/unloaded or a positive `CInteriorProxy` handle when inside an interior.
pub fn get_interior_at_coords(pos: Vec3) -> i32 {
    let b = base();
    if b == 0 || !pos.x.is_finite() || !pos.y.is_finite() || !pos.z.is_finite() {
        return 0;
    }
    #[repr(C, align(16))]
    struct AlignedVec4([f32; 4]);
    let f: unsafe extern "win64" fn(*const AlignedVec4) -> i32 =
        unsafe { std::mem::transmute(b + RVA_GET_INTERIOR_AT_COORDS) };
    let v = AlignedVec4([pos.x, pos.y, pos.z, 0.0]);
    unsafe { f(&v) }
}

/// Resolves a live `CInteriorProxy*` from its handle via `CInteriorProxy::sm_Pool` (`0x09E5_76C8`).
pub fn interior_proxy_from_handle(handle: i32) -> Option<usize> {
    if handle <= 0 {
        return None;
    }
    let b = base();
    if b == 0 {
        return None;
    }
    unsafe {
        let pool = rd::<usize>(b + RVA_INTERIOR_PROXY_POOL)?;
        if !is_valid_ptr(pool) {
            return None;
        }
        let storage = rd::<usize>(pool)?;
        let stride = rd::<u32>(pool + 0x08)? as usize;
        let count = rd::<u32>(pool + 0x0C)? as usize;
        let flags_ptr = rd::<usize>(pool + 0x28)?;
        let live_mask = rd::<u32>(pool + 0x30)?;
        let idx = ((handle as u32) >> 8) as usize;
        if idx >= count || !is_valid_ptr(storage) || !is_valid_ptr(flags_ptr) {
            return None;
        }
        let fl = rd::<u32>(flags_ptr + idx * 4)?;
        if (!fl & live_mask) != 0 {
            return None;
        }
        let gen_bits = ((handle as u32) << 24) ^ fl;
        if (gen_bits & 0x7F00_0000) != 0 {
            return None;
        }
        Some(storage + idx * stride)
    }
}

/// Reads `(arch_key, bbox_min, bbox_max)` from a live `CInteriorProxy` handle.
pub fn interior_proxy_info(handle: i32) -> Option<(u64, Vec3, Vec3)> {
    let proxy = interior_proxy_from_handle(handle)?;
    unsafe {
        let arch_key = rd::<u64>(proxy + PROXY_ARCH_KEY_OFF)?;
        let bmin = rd::<[f32; 3]>(proxy + PROXY_BBOX_MIN_OFF)?;
        let bmax = rd::<[f32; 3]>(proxy + PROXY_BBOX_MAX_OFF)?;
        if bmin.iter().all(|v| v.is_finite()) && bmax.iter().all(|v| v.is_finite()) {
            Some((arch_key, Vec3::new(bmin[0], bmin[1], bmin[2]), Vec3::new(bmax[0], bmax[1], bmax[2])))
        } else {
            None
        }
    }
}

/// Reads an entity's `fwInteriorLocation` (`[ent + 0xA0]`, normalized `0 -> 0xFFFC_FFFF`).
pub fn entity_interior_location(ent: usize) -> u32 {
    if !is_valid_ptr(ent) {
        return 0xFFFC_FFFF;
    }
    match unsafe { rd::<u32>(ent + 0xA0) }.unwrap_or(0xFFFC_FFFF) {
        0 => 0xFFFC_FFFF,
        loc => loc,
    }
}

/// Probes vertically downward at `(x, y)` from `ref_z + 0.50` down to `ref_z - 2.20` against static
/// world/interior geometry (`WORLD_PROBE_FLAGS_MAP`) and returns a safe standing ped position
/// `(x, y, floor_z + 0.95)` only if solid floor exists on the same floor (`[ref_z - 1.80, ref_z + 0.35]`)
/// and there is no solid ceiling/wall blocking the ped torso at `floor_z + 0.40 .. floor_z + 1.65`.
pub fn probe_floor_stand_pos(x: f32, y: f32, ref_z: f32) -> Option<Vec3> {
    let hit = probe_world_ray(
        Vec3::new(x, y, ref_z + 0.50),
        Vec3::new(x, y, ref_z - 2.20),
        WORLD_PROBE_FLAGS_MAP,
    )?;
    if hit.z < ref_z - 1.80 || hit.z > ref_z + 0.35 {
        return None;
    }
    // Verify clear torso/headroom above the floor against map AND furniture/props so we never
    // spawn a companion overlapping a bed, couch, table, pillar, or low ceiling.
    let headroom_blocked = probe_world_ray(
        Vec3::new(x, y, hit.z + 0.35),
        Vec3::new(x, y, hit.z + 1.65),
        WORLD_PROBE_FLAGS_MAP_AND_PROPS,
    )
    .is_some();
    if headroom_blocked {
        return None;
    }
    Some(Vec3::new(x, y, hit.z + 0.95))
}

/// Scans `CDoorSystemData::sm_Pool` (`0x07C2_2DF0`) for real live doors on the same floor as
/// `origin` (`|door.z - origin.z| <= max_dz`, horizontal distance `<= max_xy`).
/// Returns `(door_pos, door_fwd, is_locked)` sorted by 2D distance ascending.
pub fn scan_same_floor_doors(origin: Vec3, max_xy: f32, max_dz: f32) -> Vec<(Vec3, Vec3, bool)> {
    let mut out = Vec::new();
    let b = base();
    if b == 0 || !origin.x.is_finite() || !origin.y.is_finite() || !origin.z.is_finite() {
        return out;
    }
    let get_door_ent: unsafe extern "win64" fn(u32) -> usize =
        unsafe { std::mem::transmute(b + RVA_GET_DOOR_ENTITY) };
    unsafe {
        let Some(pool) = rd::<usize>(b + RVA_DOOR_SYSTEM_POOL) else { return out };
        if !is_valid_ptr(pool) {
            return out;
        }
        let Some(storage) = rd::<usize>(pool) else { return out };
        let Some(stride) = rd::<u32>(pool + 0x08).map(|s| s as usize) else { return out };
        let Some(count) = rd::<u32>(pool + 0x0C).map(|c| (c as usize).min(16384)) else { return out };
        let Some(flags_ptr) = rd::<usize>(pool + 0x28) else { return out };
        let Some(live_mask) = rd::<u32>(pool + 0x30) else { return out };
        if !is_valid_ptr(storage) || !is_valid_ptr(flags_ptr) || stride < 0x40 {
            return out;
        }
        for i in 0..count {
            let Some(fl) = rd::<u32>(flags_ptr + i * 4) else { continue };
            if (!fl & live_mask) != 0 {
                continue;
            }
            let door_data = storage + i * stride;
            let Some(ent_id) = rd::<u32>(door_data + DOOR_ENTITY_ID_OFF) else { continue };
            if ent_id == 0x1_FFFF {
                continue;
            }
            let ent = get_door_ent(ent_id);
            if !is_valid_ptr(ent) {
                continue;
            }
            let Some(dpos) = entity_world_pos(ent) else { continue };
            if (dpos.z - origin.z).abs() > max_dz || dpos.dist_2d(origin) > max_xy {
                continue;
            }
            let fwd_raw = rd::<[f32; 3]>(ent + ENT_FWD_OFF).unwrap_or([0.0, 1.0, 0.0]);
            let fwd = Vec3::new(fwd_raw[0], fwd_raw[1], 0.0).normalize();
            let flags = rd::<u32>(door_data + DOOR_FLAGS_OFF).unwrap_or(0);
            let locked = (flags & DOOR_LOCK_MASK) != 0;
            out.push((dpos, fwd, locked));
        }
    }
    out.sort_by(|a, b| a.0.dist_2d(origin).total_cmp(&b.0.dist_2d(origin)));
    out
}

/// Refines a candidate scene anchor `(pos, yaw)` against GTA 6's real physics world boundaries:
/// 1. Snaps vertical anchor height cleanly to `surface_z + 0.96` (measured by downward `WorldProbe`)
///    so actors never sink below decks/floors when a partner is still on stairs.
/// 2. Casts 8 radial horizontal probes at knee (`+0.35 m`) and waist (`+0.78 m`) heights against
///    walls and furniture (`0x2084`), gently pushing the anchor away from any nearby obstacle
///    (up to `0.65 m`, re-verified with a clear path + solid floor check so we never push off a deck
///    or through a wall).
pub fn adjust_anchor_for_boundaries(pos: Vec3, yaw: f32) -> Vec3 {
    const STANDING_CENTER_ABOVE_FLOOR: f32 = 0.96;
    const PROBE_RADIUS: f32 = 0.85;
    const MAX_PUSH_M: f32 = 0.65;

    let Some(surface_z) = probe_surface_z(pos.x, pos.y, pos.z) else {
        return pos;
    };
    let mut best_x = pos.x;
    let mut best_y = pos.y;
    let mut best_surface_z = surface_z;

    let mut push_x = 0.0f32;
    let mut push_y = 0.0f32;
    let mut hit_count = 0u32;
    for k in 0..8 {
        let ang = yaw + (k as f32) * (std::f32::consts::FRAC_PI_4);
        let dx = ang.cos();
        let dy = ang.sin();
        let mut closest = PROBE_RADIUS;
        for &h in &[0.35f32, 0.78f32] {
            let s = Vec3::new(pos.x, pos.y, surface_z + h);
            let e = Vec3::new(pos.x + dx * PROBE_RADIUS, pos.y + dy * PROBE_RADIUS, surface_z + h);
            if let Some(hit) = probe_world_ray(s, e, WORLD_PROBE_FLAGS_MAP_AND_PROPS) {
                let d = ((hit.x - pos.x).powi(2) + (hit.y - pos.y).powi(2)).sqrt();
                if d < closest {
                    closest = d;
                }
            }
        }
        if closest < PROBE_RADIUS {
            hit_count += 1;
            let pen = PROBE_RADIUS - closest;
            push_x -= dx * pen;
            push_y -= dy * pen;
        }
    }

    let push_len = (push_x * push_x + push_y * push_y).sqrt();
    if push_len > 0.04 {
        let scale = push_len.min(MAX_PUSH_M) / push_len;
        let cand_x = pos.x + push_x * scale;
        let cand_y = pos.y + push_y * scale;
        // Verify clear path to candidate AND solid same-level floor underneath candidate.
        let path_clear = probe_world_ray(
            Vec3::new(pos.x, pos.y, surface_z + 0.55),
            Vec3::new(cand_x, cand_y, surface_z + 0.55),
            WORLD_PROBE_FLAGS_MAP_AND_PROPS,
        )
        .is_none();
        if path_clear {
            if let Some(cand_surf) = probe_surface_z(cand_x, cand_y, pos.z) {
                if (cand_surf - surface_z).abs() <= 0.35 {
                    best_x = cand_x;
                    best_y = cand_y;
                    best_surface_z = cand_surf;
                }
            }
        }
    }

    let out = Vec3::new(best_x, best_y, best_surface_z + STANDING_CENTER_ABOVE_FLOOR);
    tracing::info!(
        "intimacy[boundary]: in=({:.2},{:.2},{:.2}) surface_z={:.2}->{:.2} hits={hit_count} shift=({:+.2},{:+.2}) -> anchor=({:.2},{:.2},{:.2})",
        pos.x,
        pos.y,
        pos.z,
        surface_z,
        best_surface_z,
        best_x - pos.x,
        best_y - pos.y,
        out.x,
        out.y,
        out.z,
    );
    out
}

/// Enables or disables `ped`'s collision capsule (`SET_ENTITY_COLLISION` direct `0x1420833E0`).
pub unsafe fn set_entity_collision_locked(ped: usize, enable: bool) {
    let b = base();
    if b == 0 || !is_ped_live(ped) {
        return;
    }
    let f: unsafe extern "system" fn(usize, u8, u8, u8) =
        unsafe { std::mem::transmute(b + RVA_SET_ENTITY_COLLISION) };
    unsafe { f(ped, u8::from(enable), 0, 1) };
}

/// Hides or restores a live `CObject*` (and any attached children such as a hinged box lid)
/// using GTA 6's real `CEntity::SetIsVisibleForModule` (`0x140B19CC0`, module bit 15).
/// Caller holds `RVA_NATIVES_LOCK`.
pub unsafe fn set_object_visible_locked(obj: usize, visible: bool) {
    let b = base();
    if b == 0 || !is_object_live(obj) {
        return;
    }
    const INTIMACY_VIS_MODULE_BIT: u32 = 15;
    let f: unsafe extern "system" fn(usize, u32, u8, u8) =
        unsafe { std::mem::transmute(b + RVA_SET_ENTITY_VISIBLE_MODULE) };
    unsafe { f(obj, INTIMACY_VIS_MODULE_BIT, u8::from(visible), 1) };
}

/// Teleports `ped`'s physics & world transform cleanly to `(pos, yaw_rad)` (`SET_ENTITY_COORDS` `0x141B74350`).
/// Passes `arg4 = 1` (`keepTasks`: skips `0x141C97B40` / `CLEAR_PED_TASKS`, preventing task-tree teardown
/// races & preserving Mandy's Pipework `CAnimScene` task) and `arg5 = 1` (`keepAttached`: skips `0x1453ECC10`).
pub unsafe fn set_entity_coords_locked(ped: usize, pos: Vec3, yaw_rad: f32) {
    let b = base();
    if b == 0 {
        return;
    }
    let Some(r) = (unsafe { entity_to_ref16_locked(ped) }) else { return };
    #[repr(C, align(16))]
    struct Coords4([f32; 4]);
    let coords = Coords4([pos.x, pos.y, pos.z, 0.0]);
    let f: unsafe extern "system" fn(*const EntityRef16, *const Coords4, f32, u8, u8, f32) =
        unsafe { std::mem::transmute(b + RVA_SET_ENTITY_COORDS) };
    unsafe { f(&r, &coords, yaw_rad, 1, 1, 0.0) };
}

/// Posts a native GTA 6 Type 1 on-screen feed toast (`0x14225C6F0`, verified against `game_scarlett_master.exe`).
/// Safe no-op if the game's feed system is not initialized yet.
pub unsafe fn post_feed_toast_locked(title: &std::ffi::CStr, body: &std::ffi::CStr, duration_secs: f32) -> bool {
    let b = base();
    if b == 0 {
        return false;
    }
    let Some(guard) = (unsafe { rd::<i32>(b + RVA_FEED_GUARD) }) else { return false };
    // MSVC thread-safe static guard: 0 = uninit, -1 = initializing, any other value = built.
    if ((guard.wrapping_add(1)) & !1) == 0 {
        return false;
    }
    let Some(feed_obj) = (unsafe { rd::<usize>(b + RVA_FEED_OBJ_PTR) }) else { return false };
    if !is_valid_ptr(feed_obj) {
        return false;
    }

    #[repr(C, align(16))]
    struct FeedMsgType1 {
        raw: [u8; 0x70],
    }
    let mut msg = FeedMsgType1 { raw: [0u8; 0x70] };
    unsafe {
        // +0x34 hash = 0 (already zeroed), +0x48 type = 1, +0x4C duration, +0x60 title, +0x68 body
        let p = msg.raw.as_mut_ptr();
        std::ptr::write_unaligned(p.add(0x48) as *mut u32, 1u32);
        std::ptr::write_unaligned(p.add(0x4C) as *mut f32, duration_secs.clamp(1.5, 15.0));
        std::ptr::write_unaligned(p.add(0x60) as *mut *const i8, title.as_ptr());
        std::ptr::write_unaligned(p.add(0x68) as *mut *const i8, body.as_ptr());

        let post: unsafe extern "system" fn(usize, *const FeedMsgType1) =
            std::mem::transmute(b + RVA_FEED_POST_TYPE1);
        post(feed_obj, &msg);
    }
    true
}

/// Posts a 100% native GTA 6 Modal Choice Dialog (`FeedsRoot.ModalDialogFeed`, Channel 7) using
/// `ModalItemCtor` (`0x14237F610`) and `PostModalDialog` (`0x14225CCB0`).
/// Returns the live feed handle (> 0) on success, or 0 if the feed manager is not initialized yet.
/// Every label hash is served natively through `bbc_mods::pause_entries::set_label` (or stock GXT2 hashes).
pub unsafe fn post_modal_dialog_locked(
    title_hash: u32,
    body_hash: u32,
    accept_hash: u32,
    option_hash: u32,
    back_hash: u32,
) -> u32 {
    let b = base();
    if b == 0 {
        return 0;
    }
    let Some(guard) = (unsafe { rd::<i32>(b + RVA_FEED_GUARD) }) else { return 0 };
    if ((guard.wrapping_add(1)) & !1) == 0 {
        return 0;
    }
    let Some(feed_obj) = (unsafe { rd::<usize>(b + RVA_FEED_OBJ_PTR) }) else { return 0 };
    if !is_valid_ptr(feed_obj) {
        return 0;
    }

    #[repr(C, align(16))]
    struct ModalDialogItem {
        raw: [u8; 0xF8],
    }
    let mut item = ModalDialogItem { raw: [0u8; 0xF8] };
    unsafe {
        let ctor: unsafe extern "system" fn(*mut ModalDialogItem) -> *mut ModalDialogItem =
            std::mem::transmute(b + RVA_MODAL_ITEM_CTOR);
        ctor(&mut item);

        let p = item.raw.as_mut_ptr();
        // Verified from `ShowModalCaller2` (`0x142894329..0x142894568`) and `BuildModalStruct` (`0x1427E6830`):
        // +0x34 = 0xF77A5ECE (modal dialog style), +0x4C = -1.0f (stay open until dismissed)
        std::ptr::write_unaligned(p.add(0x34) as *mut u32, 0xF77A_5ECEu32);
        std::ptr::write_unaligned(p.add(0x4C) as *mut f32, -1.0f32);
        std::ptr::write_unaligned(p.add(0x58) as *mut u32, title_hash);
        std::ptr::write_unaligned(p.add(0x68) as *mut u32, body_hash);

        // Native button slots (`{ vtable, u32 text_hash, u8 visible, u8 enabled, pad }`):
        // +0x78 AcceptButton (`+0x80` hash, `+0x84` visible|enabled)
        // +0x98 BackButton   (`+0xA0` hash, `+0xA4` visible|enabled)
        // +0xB8 OptionButton (`+0xC0` hash, `+0xC4` visible|enabled)
        if accept_hash != 0 {
            std::ptr::write_unaligned(p.add(0x80) as *mut u32, accept_hash);
            std::ptr::write_unaligned(p.add(0x84) as *mut u16, 0x0101u16);
        }
        if back_hash != 0 {
            std::ptr::write_unaligned(p.add(0xA0) as *mut u32, back_hash);
            std::ptr::write_unaligned(p.add(0xA4) as *mut u16, 0x0101u16);
        }
        if option_hash != 0 {
            std::ptr::write_unaligned(p.add(0xC0) as *mut u32, option_hash);
            std::ptr::write_unaligned(p.add(0xC4) as *mut u16, 0x0101u16);
        }

        let post: unsafe extern "system" fn(usize, *const ModalDialogItem) -> u32 =
            std::mem::transmute(b + RVA_FEED_POST_MODAL);
        post(feed_obj, &item)
    }
}

/// Dismisses a live GTA 6 native Modal Dialog (Channel 7) cleanly by handle (`0x14225D290`).
pub unsafe fn dismiss_modal_dialog_locked(handle: u32) {
    if handle == 0 {
        return;
    }
    let b = base();
    if b == 0 {
        return;
    }
    let Some(guard) = (unsafe { rd::<i32>(b + RVA_FEED_GUARD) }) else { return };
    if ((guard.wrapping_add(1)) & !1) == 0 {
        return;
    }
    let Some(feed_obj) = (unsafe { rd::<usize>(b + RVA_FEED_OBJ_PTR) }) else { return };
    if !is_valid_ptr(feed_obj) {
        return;
    }
    unsafe {
        let dismiss: unsafe extern "system" fn(usize, u32, u32) =
            std::mem::transmute(b + RVA_FEED_DISMISS);
        dismiss(feed_obj, 7, handle);
    }
}

/// Returns `CProgressionMgr*` via `GetMissionProgressionMgr()` (`0x140203E00`) once the game world
/// (`local_player_ped`) and progression root singleton (`[b + 0x0A92_2F98]`) are both live.
pub fn get_progression_mgr() -> Option<usize> {
    let b = base();
    if b == 0 || local_player_ped().is_none() {
        return None;
    }
    let root = unsafe { rd::<usize>(b + RVA_PROGRESSION_ROOT_PTR)? };
    if !is_valid_ptr(root) {
        return None;
    }
    let f: unsafe extern "win64" fn() -> usize = unsafe { std::mem::transmute(b + RVA_GET_PROGRESSION_MGR) };
    let mgr = unsafe { f() };
    is_valid_ptr(mgr).then_some(mgr)
}

/// Returns true if Pipework (`COM_KBOS_NEIGHB`, `0xC851_3199`) has been completed in the active savegame,
/// queried directly through GTA 6's native `uiUnlockEvaluatorMission::Evaluate(0, 0xC851_3199)` (`0x14238E4C0`).
pub fn is_pipework_completed() -> bool {
    let b = base();
    if b == 0 || get_progression_mgr().is_none() {
        return false;
    }
    let eval: unsafe extern "win64" fn(usize, u32) -> u8 =
        unsafe { std::mem::transmute(b + RVA_MISSION_UNLOCK_EVAL) };
    unsafe { eval(0, MISSION_HASH_PIPEWORK) != 0 }
}

/// Diagnostic snapshot of live mission/progression candidate fields for runtime verification.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MissionProbeSnapshot {
    pub prog_0c: u32,
    pub prog_10: u32,
    pub prog_14: u32,
    pub prog_18: u32,
    pub prog_64: u32,
    pub prog_68: u32,
    pub prog_78: u32,
    pub prog_258: u16,
    pub prog_288: u16,
    pub prog_2b8: u16,
    pub prog_2d0: u16,
    pub prog_3d0: u32,
    pub misc_a8: u8,
    pub misc_a9: u8,
    pub misc_aa: u8,
}

/// Read-only probe of `CProgressionMgr` and adjacent `MISC` bool globals (`0x1498F84A8..0x1498F84AA`)
/// to identify GTA 6's live active-mission indicator without guessing.
pub fn probe_mission_candidates() -> Option<MissionProbeSnapshot> {
    let b = base();
    let mgr = get_progression_mgr()?;
    if b == 0 {
        return None;
    }
    Some(MissionProbeSnapshot {
        prog_0c: unsafe { rd::<u32>(mgr + 0x0C).unwrap_or(0) },
        prog_10: unsafe { rd::<u32>(mgr + 0x10).unwrap_or(0) },
        prog_14: unsafe { rd::<u32>(mgr + 0x14).unwrap_or(0) },
        prog_18: unsafe { rd::<u32>(mgr + 0x18).unwrap_or(0) },
        prog_64: unsafe { rd::<u32>(mgr + 0x64).unwrap_or(0) },
        prog_68: unsafe { rd::<u32>(mgr + 0x68).unwrap_or(0) },
        prog_78: unsafe { rd::<u32>(mgr + 0x78).unwrap_or(0) },
        prog_258: unsafe { rd::<u16>(mgr + 0x258).unwrap_or(0) },
        prog_288: unsafe { rd::<u16>(mgr + 0x288).unwrap_or(0) },
        prog_2b8: unsafe { rd::<u16>(mgr + 0x2B8).unwrap_or(0) },
        prog_2d0: unsafe { rd::<u16>(mgr + 0x2D0).unwrap_or(0) },
        prog_3d0: unsafe { rd::<u32>(mgr + 0x3D0).unwrap_or(0) },
        misc_a8: unsafe { rd::<u8>(b + 0x098F_84A8).unwrap_or(0) },
        misc_a9: unsafe { rd::<u8>(b + 0x098F_84A9).unwrap_or(0) },
        misc_aa: unsafe { rd::<u8>(b + 0x098F_84AA).unwrap_or(0) },
    })
}

/// Returns true if a story mission is currently active.
/// PROBE BUILD: temporarily returns `false` while `probe_mission_candidates()` logs live free-roam
/// vs mission values (`[CProgressionMgr + 0x64/+0x68]` were proven to hold chapter/flow hashes
/// `0x5b5eeffe`/`0x25350e5c` in free-roam, NOT active mission hashes).
pub fn is_on_mission() -> bool {
    false
}

/// Read-only check whether GTA 6's native `cellphone` `UIApp` (`0xC44A_10D7`) is currently active.
/// Verified against `IsUIAppActive` (`0x14006E5D0` -> `0x14555BDF0` -> `0x145229600`):
/// `add rcx, 0x18; movzx ecx, byte [rcx + 0x22]; cmp cl, 2; sete al` -> `byte [app + 0x3A] == 2`.
pub fn is_cellphone_active() -> bool {
    let b = base();
    if b == 0 {
        return false;
    }
    let Some(mgr) = (unsafe { rd::<usize>(b + RVA_UIAPP_MGR_PTR) }).filter(|&p| is_valid_ptr(p)) else {
        return false;
    };
    let Some(entries) = (unsafe { rd::<usize>(mgr + 0x20) }).filter(|&p| is_valid_ptr(p)) else {
        return false;
    };
    let count = unsafe { rd::<u16>(mgr + 0x28).unwrap_or(0) }.min(64) as usize;
    for i in 0..count {
        if unsafe { rd::<u32>(entries + i * 16) } == Some(CELLPHONE_APP_HASH) {
            if let Some(app) = (unsafe { rd::<usize>(entries + i * 16 + 8) }).filter(|&p| is_valid_ptr(p)) {
                return unsafe { rd::<u8>(app + 0x3A) } == Some(2);
            }
        }
    }
    false
}

/// Queues a native `cellphone` UIApp state transition (`UIAPPS::REQUEST_UIAPP_TRANSITION_BY_HASH`, `0x1444D0A50`).
pub fn request_cellphone_transition(trans_hash: u32) -> bool {
    let b = base();
    if b == 0 {
        return false;
    }
    let f: unsafe extern "win64" fn(u32, u32) -> u8 =
        unsafe { std::mem::transmute(b + RVA_REQUEST_UIAPP_TRANSITION) };
    unsafe { f(CELLPHONE_APP_HASH, trans_hash) != 0 }
}

/// Plays GTA 6's authentic smartphone SMS chime (`Text_Alert` on `Phone_SoundSet_Default`) via
/// `PlaySoundFrontend` (`0x1443DD870`).
pub fn play_text_alert_sound() {
    let b = base();
    if b == 0 {
        return;
    }
    unsafe {
        let hash32: unsafe extern "win64" fn(u32, *const i8) -> u32 = std::mem::transmute(b + RVA_HASH32_NS);
        let play: unsafe extern "win64" fn(u32, *const i8, u32) = std::mem::transmute(b + RVA_PLAY_SOUND_FRONTEND);
        let sound_hash = hash32(0, c"Text_Alert".as_ptr());
        play(sound_hash, c"Phone_SoundSet_Default".as_ptr(), 0);
    }
}

// ============================================================================
// Milestone 3 Engine Helpers (Model Streaming, World Ped Spawn/Destroy,
// Ped Alive/Vehicle Queries, Native AI Tasks, Native Blips & GPS Route)
// ============================================================================

#[repr(C, align(16))]
#[derive(Clone, Copy)]
pub struct AlignedVec4(pub [f32; 4]);

#[repr(C, align(16))]
#[derive(Clone, Copy)]
pub struct Mat34V {
    pub right: [f32; 4],
    pub fwd: [f32; 4],
    pub up: [f32; 4],
    pub pos: [f32; 4],
}

impl Mat34V {
    /// Builds a clean upright GTA 6 world matrix (`+Y` forward at `yaw = 0`, matching `entity_yaw` / `atan2(-fwd.x, fwd.y)`).
    pub fn from_pos_yaw(pos: Vec3, yaw: f32) -> Self {
        let s = yaw.sin();
        let c = yaw.cos();
        Self {
            right: [c, s, 0.0, 0.0],
            fwd: [-s, c, 0.0, 0.0],
            up: [0.0, 0.0, 1.0, 0.0],
            pos: [pos.x, pos.y, pos.z, 0.0],
        }
    }
}

/// Pinned 2-stage TLS-free streaming handle for a single ped model (e.g. `MANDY_MODEL_KEY`).
#[repr(C, align(16))]
pub struct PinnedPedModelReq {
    ityp_req: [u8; 0x20],
    stage1_issued: bool,
    drawable_req: u32,
    drawable_issued: bool,
}

impl PinnedPedModelReq {
    pub fn new_boxed() -> Box<Self> {
        let mut b = Box::new(Self {
            ityp_req: [0u8; 0x20],
            stage1_issued: false,
            drawable_req: 0,
            drawable_issued: false,
        });
        unsafe {
            std::ptr::write_unaligned(b.ityp_req.as_mut_ptr().add(0x08) as *mut u16, 1u16);
        }
        b
    }

    /// Advances Stage 1 (`CModelRequest::Request`) -> Stage 2 (`strModelRequest::Request`, `flags=0x16`)
    /// and returns `Some(model_idx)` once `CModelInfo::HasLoaded(model_idx)` reports the ped model is ready in VRAM.
    pub unsafe fn poll_ready_locked(&mut self, mm64: u64) -> Option<u32> {
        let b = base();
        if b == 0 || mm64 == 0 {
            return None;
        }
        if !self.stage1_issued {
            let req_fn: unsafe extern "win64" fn(*mut u8, u64) -> u8 =
                unsafe { std::mem::transmute(b + RVA_MODEL_REQ_REQUEST) };
            let ok = unsafe { req_fn(self.ityp_req.as_mut_ptr(), mm64) != 0 };
            self.stage1_issued = true;
            tracing::info!("intimacy[stream]: Stage1 CModelRequest(mm64={mm64:#018x}) -> ok={ok}");
        }
        let (model_idx, _mi) = lookup_model(mm64)?;
        if !self.drawable_issued {
            let is_req_fn: unsafe extern "win64" fn(*const u32) -> u8 =
                unsafe { std::mem::transmute(b + RVA_STR_REQ_HAS_LOADED) };
            if unsafe { is_req_fn(&self.drawable_req) } == 0 {
                let zero_u32: u32 = 0;
                let zero_u128: [u8; 16] = [0u8; 16];
                let str_req_fn: unsafe extern "win64" fn(
                    *mut u32,
                    *const u32,
                    usize,
                    *const u32,
                    u8,
                    u8,
                    u8,
                    *const [u8; 16],
                ) = unsafe { std::mem::transmute(b + RVA_STR_REQ_MODEL) };
                unsafe {
                    str_req_fn(
                        &mut self.drawable_req,
                        &model_idx,
                        b + RVA_STR_REQ_TAG,
                        &zero_u32,
                        0x16,
                        1,
                        0,
                        &zero_u128,
                    );
                }
            }
            self.drawable_issued = true;
            tracing::info!(
                "intimacy[stream]: Stage2 StrReqModel(mm64={mm64:#018x}, idx={model_idx}) -> handle={:#06x}",
                self.drawable_req
            );
        }
        let has_loaded: unsafe extern "win64" fn(u32) -> u8 =
            unsafe { std::mem::transmute(b + RVA_MODEL_HAS_LOADED) };
        if unsafe { has_loaded(model_idx) } != 0 {
            Some(model_idx)
        } else {
            None
        }
    }

    /// Cleanly releases both Stage 2 and Stage 1 streaming refs (safe to call even if never issued).
    pub unsafe fn release_locked(&mut self) {
        let b = base();
        if b == 0 {
            return;
        }
        if self.drawable_issued {
            let rel2: unsafe extern "win64" fn(*mut u32) =
                unsafe { std::mem::transmute(b + RVA_STR_REQ_RELEASE) };
            unsafe { rel2(&mut self.drawable_req) };
            self.drawable_req = 0;
            self.drawable_issued = false;
        }
        if self.stage1_issued {
            let rel1: unsafe extern "win64" fn(*mut u8) =
                unsafe { std::mem::transmute(b + RVA_MODEL_REQ_RELEASE) };
            unsafe { rel1(self.ityp_req.as_mut_ptr()) };
            self.ityp_req = [0u8; 0x20];
            unsafe {
                std::ptr::write_unaligned(self.ityp_req.as_mut_ptr().add(0x08) as *mut u16, 1u16);
            }
            self.stage1_issued = false;
        }
    }
}

/// Scans `model_idx`'s native look table (`0x145B56120` -> `0x141D6FCE0`) for the look entry whose
/// `outfit_store_id` (`+0x04`) or `look_id` (`+0x00`) matches `want_outfit_id` (scanning up to 512
/// entries so large stage-dancer pools such as Malena's 168-outfit pool are covered completely),
/// and builds its exact 12-byte `CPedCreateParams` look descriptor via `RVA_DEFAULT_LOOK` (`0x145B56080`).
pub fn find_model_look_by_outfit(model_idx: u32, want_outfit_id: u32) -> Option<[u8; 12]> {
    let b = base();
    if b == 0 || (model_idx & NO_MODEL) == NO_MODEL {
        return None;
    }
    let get_entry: unsafe extern "win64" fn(u32, u32) -> usize =
        unsafe { std::mem::transmute(b + RVA_GET_MODEL_LOOK_ENTRY) };

    let mut found_idx: Option<u32> = None;
    let mut total_entries = 0u32;
    let mut summary = String::new();
    for idx in 0..512u32 {
        let entry = unsafe { get_entry(model_idx, idx) };
        if !is_valid_ptr(entry) {
            break;
        }
        total_entries += 1;
        let look_id = unsafe { rd::<u32>(entry) }.unwrap_or(0);
        let outfit_id = unsafe { rd::<u32>(entry + 4) }.unwrap_or(0);
        if idx < 12 {
            if !summary.is_empty() {
                summary.push_str(", ");
            }
            summary.push_str(&format!("#{idx}:look={look_id:#010x}/outfit={outfit_id:#010x}"));
        }
        if (outfit_id == want_outfit_id || look_id == want_outfit_id) && found_idx.is_none() {
            found_idx = Some(idx);
        }
    }
    tracing::info!(
        "intimacy[look]: model_idx={model_idx} want_outfit={want_outfit_id:#010x} matched={found_idx:?} total={total_entries} sample=[{summary}]"
    );
    let idx = found_idx?;
    default_model_look(model_idx, idx)
}

/// Builds the 12-byte `CPedCreateParams` look descriptor for `look_idx` on `model_idx` via
/// `RVA_DEFAULT_LOOK` (`0x145B56080`), returning `None` if the look ID is zero.
pub fn default_model_look(model_idx: u32, look_idx: u32) -> Option<[u8; 12]> {
    let b = base();
    if b == 0 || (model_idx & NO_MODEL) == NO_MODEL {
        return None;
    }
    let build_look: unsafe extern "win64" fn(*mut u8, u32, u32) =
        unsafe { std::mem::transmute(b + RVA_DEFAULT_LOOK) };
    let mut buf = [0u8; 16];
    unsafe { build_look(buf.as_mut_ptr(), model_idx, look_idx) };
    let mut out = [0u8; 12];
    out.copy_from_slice(&buf[..12]);
    let out_id = u32::from_le_bytes([out[0], out[1], out[2], out[3]]);
    (out_id != 0).then_some(out)
}

/// Checks whether a 12-byte look descriptor is already resident in VRAM (`HasLookLoaded` `0x14032AC60`).
pub fn has_look_loaded(model_idx: u32, look12: &[u8; 12]) -> bool {
    let b = base();
    if b == 0 || (model_idx & NO_MODEL) == NO_MODEL {
        return false;
    }
    let f: unsafe extern "win64" fn(u32, *const u8, u8) -> u8 =
        unsafe { std::mem::transmute(b + RVA_HAS_LOOK_LOADED) };
    unsafe { f(model_idx, look12.as_ptr(), 0) != 0 }
}

/// Requests streaming of a single 12-byte look descriptor onto `model_idx` via `RVA_LOAD_LOOK` (`0x145BAFA20`).
/// MUST be called from the streaming-safe main-thread tick (`hook_every_frame_stream` `0x140C4CE10`).
/// Passes `flags = 0x22` (matching `CPedFactory::CreatePedDirect` @ `0x143B6A7BB`) and returns the
/// resolved 12-byte look descriptor written back into `kept` by `RVA_LOAD_LOOK` plus `has_look_loaded`.
pub fn request_load_look_on_stream_thread(model_idx: u32, look12: [u8; 12]) -> ([u8; 12], bool) {
    let b = base();
    if b == 0 || (model_idx & NO_MODEL) == NO_MODEL {
        return (look12, false);
    }
    let orig_id = u32::from_le_bytes([look12[0], look12[1], look12[2], look12[3]]);
    let mut look16 = [0u8; 16];
    look16[..12].copy_from_slice(&look12);
    let kept: &'static mut [u8; 16] = Box::leak(Box::new(look16));
    let out: &'static mut [u8; 0x40] = Box::leak(Box::new([0u8; 0x40]));
    let load_look: unsafe extern "win64" fn(*mut u8, u32, *mut u8, u8) =
        unsafe { std::mem::transmute(b + RVA_LOAD_LOOK) };
    unsafe { load_look(out.as_mut_ptr(), model_idx, kept.as_mut_ptr(), 0x22) };
    let mut resolved = [0u8; 12];
    resolved.copy_from_slice(&kept[..12]);
    let res_id = u32::from_le_bytes([resolved[0], resolved[1], resolved[2], resolved[3]]);
    let final_look = if res_id != 0 { resolved } else { look12 };
    let out_handle = u16::from_le_bytes([out[0], out[1]]) & 0x3FFF;
    let loaded = has_look_loaded(model_idx, &final_look);
    tracing::info!(
        "intimacy[look]: streamed look orig={orig_id:#010x} -> resolved={res_id:#010x} onto model_idx={model_idx} (handle={out_handle:#x}, loaded={loaded})"
    );
    (final_look, loaded)
}

/// Attaches (if absent) GTA 6's native `CEntityPromptNameComponent` (ECS slot `0x6a`) onto `ped` and writes
/// `label_hash` at `+0x20` so lock-on HUD prompts display e.g. `"MANDY"` (`0x2CF6_1041`) instead of `"LOCAL"`.
/// Verified against `0x142FF4F50` -> `0x1430454B0` -> `0x142751110` / `0x141A5CAE0`.
/// Call on the script thread under `RVA_NATIVES_LOCK`.
pub unsafe fn set_ped_prompt_name_hash_locked(ped: usize, label_hash: u32) -> bool {
    let b = base();
    if b == 0 || label_hash == 0 || !is_ped_live(ped) {
        return false;
    }
    let Some(handle) = (unsafe { rd::<u32>(ped + 0x9C) }) else { return false };
    let get_comp: unsafe extern "win64" fn(u32) -> usize =
        unsafe { std::mem::transmute(b + RVA_GET_ENTITY_PROMPT_NAME_COMP) };
    let mut comp = unsafe { get_comp(handle) };
    if !is_valid_ptr(comp) {
        let mgr_va = b + RVA_ENTITY_PROMPT_NAME_MGR;
        let mgr_vtable = unsafe { rd::<usize>(mgr_va) }.unwrap_or(0);
        let pool_ptr = unsafe { rd::<usize>(b + RVA_ENTITY_PROMPT_NAME_POOL) }.unwrap_or(0);
        if !is_valid_ptr(mgr_vtable) || !is_valid_ptr(pool_ptr) {
            tracing::warn!(
                "intimacy[name]: CEntityPromptNameComponent pool/mgr not ready (vtable={mgr_vtable:#x}, pool={pool_ptr:#x})"
            );
            return false;
        }
        let add_comp: unsafe extern "win64" fn(usize, usize, u32, usize) -> usize =
            unsafe { std::mem::transmute(b + RVA_ADD_ENTITY_PROMPT_NAME_COMP) };
        comp = unsafe { add_comp(mgr_va, ped, handle, 0) };
        if !is_valid_ptr(comp) {
            comp = unsafe { get_comp(handle) };
        }
    }
    if !is_valid_ptr(comp) {
        tracing::warn!("intimacy[name]: failed to attach CEntityPromptNameComponent on ped={ped:#x} handle={handle:#x}");
        return false;
    }
    unsafe {
        std::ptr::write_unaligned((comp + 0x20) as *mut u32, label_hash);
    }
    tracing::info!(
        "intimacy[name]: set CEntityPromptNameComponent @ {comp:#x} [+0x20]={label_hash:#010x} on ped={ped:#x}"
    );
    true
}

/// Spawns a live world-space `CPed*` via `CPedCreateParams::Init` (`0x1409AC2E0`) ->
/// `CPedFactory::CreatePedDirect` (`0x143B6A750`, `[params+8] = 0x22`, optional explicit 12-byte look descriptor
/// in `[params+0x54..0x60]` or stock default look if `None`) -> `CPed::PostSpawnInit(ped, 0, 0)` (`0x14128AC60`).
/// 100% TLS-free; call on script thread under `RVA_NATIVES_LOCK`.
pub unsafe fn spawn_world_ped_stock_locked(
    model_idx: u32,
    pos: Vec3,
    yaw: f32,
    look12: Option<[u8; 12]>,
) -> Option<usize> {
    let b = base();
    if b == 0 || (model_idx & NO_MODEL) == NO_MODEL || !pos.x.is_finite() || !pos.y.is_finite() || !pos.z.is_finite() {
        return None;
    }
    #[repr(C, align(16))]
    struct PedCreateParamsBuf([u8; 0x180]);
    let mut params = PedCreateParamsBuf([0u8; 0x180]);
    let mat = Mat34V::from_pos_yaw(pos, yaw);

    let init_fn: unsafe extern "win64" fn(*mut u8, *const u32, *const Mat34V) =
        unsafe { std::mem::transmute(b + RVA_PED_CREATE_PARAMS_INIT) };
    let create_fn: unsafe extern "win64" fn(*mut u8) -> usize =
        unsafe { std::mem::transmute(b + RVA_PED_CREATE_DIRECT) };
    let post_init: unsafe extern "win64" fn(usize, u32, u32) =
        unsafe { std::mem::transmute(b + RVA_PED_POST_SPAWN_INIT) };

    unsafe {
        init_fn(params.0.as_mut_ptr(), &model_idx, &mat);
        let p = params.0.as_mut_ptr();
        // Exact SP ped params verified at `0x144BF0083..0x144BF00B3` & `0x144C0CC00`,
        // with `byte [params+8] = 0x22` verified at `0x143B6A757` to apply `[params+0x54..0x60]` (or default look if 0).
        std::ptr::write_unaligned(p as *mut u16, 1u16);
        std::ptr::write_unaligned(p.add(0x04) as *mut u32, 7u32);
        *p.add(0x08) = 0x22;
        if let Some(l) = look12 {
            std::ptr::copy_nonoverlapping(l.as_ptr(), p.add(0x54), 12);
        }
        *p.add(0x60) = 0;
        std::ptr::write_unaligned(p.add(0x61) as *mut u32, 0x0101_0101u32);
        *p.add(0x69) = 1;
        *p.add(0x6D) = 1;
        *p.add(0x73) = 1;

        let ped = create_fn(p);
        if !is_valid_ptr(ped) || !is_ped_live(ped) {
            return None;
        }
        post_init(ped, 0, 0);
        Some(ped)
    }
}

/// Lock-free, double-delete-safe `CEntity::QueueDestroy(entity)` (`0x1409EA7E0`). Works on `CPed`, `CVehicle`, `CObject`.
/// Defense-in-depth: refuses to destroy the current `local_player_ped()` under any circumstance.
pub unsafe fn queue_destroy_entity_locked(ent: usize) -> bool {
    let b = base();
    if b == 0 || !is_valid_ptr(ent) || local_player_ped() == Some(ent) {
        return false;
    }
    let orig = crate::undress::ORIG_QUEUE_DESTROY_ENTITY.load(std::sync::atomic::Ordering::Acquire);
    let target = if orig != 0 { orig } else { b + RVA_QUEUE_DESTROY_ENTITY };
    let f: unsafe extern "win64" fn(usize) -> u8 = unsafe { std::mem::transmute(target) };
    unsafe { f(ent) != 0 }
}

/// Read-only, 100% TLS-free check whether `ped` is dead or dying (`0x144E23920`).
pub fn is_ped_dead_or_dying(ped: usize) -> bool {
    let b = base();
    if b == 0 || !is_ped_live(ped) {
        return true;
    }
    let Some(ped_ref) = (unsafe { rd::<u32>(ped + ENT_HANDLE_OFF) }) else {
        return true;
    };
    let f: unsafe extern "win64" fn(u32) -> u8 =
        unsafe { std::mem::transmute(b + RVA_IS_PED_DEAD_OR_DYING) };
    unsafe { f(ped_ref) != 0 }
}

/// Read-only, 100% TLS-free lookup of the `CVehicle*` `ped` is currently seated inside (`0x144DD7510`), or `None` if on foot.
pub fn ped_current_vehicle(ped: usize) -> Option<usize> {
    let b = base();
    if b == 0 || !is_ped_live(ped) {
        return None;
    }
    let ped_ref = unsafe { rd::<u32>(ped + ENT_HANDLE_OFF)? };
    let f: unsafe extern "win64" fn(u32) -> usize =
        unsafe { std::mem::transmute(b + RVA_GET_PED_VEHICLE) };
    let veh = unsafe { f(ped_ref) };
    (is_valid_ptr(veh) && is_vehicle_live(veh)).then_some(veh)
}

/// Converts any live `CEntity*` (`CPed*` or `CVehicle*`) into its 16-byte script `EntityRef16` (`0x1402A6520`, mode = 2).
pub unsafe fn entity_ptr_to_ref16_locked(ent: usize) -> Option<EntityRef16> {
    let b = base();
    if b == 0 || !is_valid_ptr(ent) {
        return None;
    }
    let mut r = EntityRef16::default();
    let f: unsafe extern "system" fn(usize, *mut EntityRef16, u32) =
        unsafe { std::mem::transmute(b + RVA_ENTITY_TO_REF16) };
    unsafe { f(ent, &mut r, 2) };
    (r.0[0] != 0 || r.0[1] != 0).then_some(r)
}

/// 16-byte GTA 6 script `GroupId` handle returned by `PED::GET_PED_GROUP_INDEX` (`0x145E8F3B0`)
/// and accepted by `SET_PED_AS_GROUP_MEMBER`, `SET_GROUP_SEPARATION_RANGE`, `SET_GROUP_FORMATION`,
/// `SET_PED_NEVER_LEAVES_GROUP`, and `IS_PED_IN_GROUP_OF`.
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GroupId16(pub [u64; 2]);

impl GroupId16 {
    #[inline]
    pub fn is_valid(&self) -> bool {
        self.0[0] != 0 || self.0[1] != 0
    }
}

/// Resolves `ped`'s native 16-byte `GroupId16` via `PED::GET_PED_GROUP_INDEX` (`0x145E8F3B0`).
/// Called on the player ped (`Jason`), returns his permanent `PLAYER_GROUP` (`[group + 0x1260] == 6`).
/// Must run on script thread under `RVA_NATIVES_LOCK`.
pub unsafe fn get_ped_group_index_locked(ped: usize) -> Option<GroupId16> {
    let b = base();
    if b == 0 || !is_ped_live(ped) {
        return None;
    }
    let mut gid = GroupId16::default();
    let f: unsafe extern "win64" fn(*mut GroupId16, usize) =
        unsafe { std::mem::transmute(b + RVA_GET_PED_GROUP_INDEX) };
    unsafe { f(&mut gid, ped) };
    gid.is_valid().then_some(gid)
}

/// Sets `CPedGroup->m_fMaxSeparation` (`+0x101C`) via `PED::SET_GROUP_SEPARATION_RANGE` (`0x144BE2E40`).
/// Must be called before `set_ped_as_group_member_locked` if the follower is farther than the default
/// separation range, because `SET_PED_AS_GROUP_MEMBER` checks `IsWithinSeparationRange` (`0x144151920`).
/// Must run on script thread under `RVA_NATIVES_LOCK`.
pub unsafe fn set_group_separation_range_locked(group: &GroupId16, range: f32) -> bool {
    let b = base();
    if b == 0 || !group.is_valid() || !range.is_finite() || range <= 0.0 {
        return false;
    }
    let f: unsafe extern "win64" fn(*const GroupId16, f32) =
        unsafe { std::mem::transmute(b + RVA_SET_GROUP_SEPARATION_RANGE) };
    unsafe { f(group, range) };
    true
}

/// Sets the group's formation enum via `PED::SET_GROUP_FORMATION` (`0x144BE2E90`, `0` = default).
/// Must run on script thread under `RVA_NATIVES_LOCK`.
pub unsafe fn set_group_formation_locked(group: &GroupId16, formation_type: i32) -> bool {
    let b = base();
    if b == 0 || !group.is_valid() {
        return false;
    }
    let f: unsafe extern "win64" fn(*const GroupId16, i32) =
        unsafe { std::mem::transmute(b + RVA_SET_GROUP_FORMATION) };
    unsafe { f(group, formation_type) };
    true
}

/// Adds `ped` as a follower in `group` via `PED::SET_PED_AS_GROUP_MEMBER` (`0x144BE21E0`).
/// Links `ped` into GTA 6's native `CPedGroupIntelligence` (`CTaskFollowLeaderInFormation` + vehicle sync).
/// Must run on script thread under `RVA_NATIVES_LOCK`.
pub unsafe fn set_ped_as_group_member_locked(ped: usize, group: &GroupId16) -> bool {
    let b = base();
    if b == 0 || !is_ped_live(ped) || !group.is_valid() {
        return false;
    }
    let Some(ped_ref) = (unsafe { entity_to_ref16_locked(ped) }) else {
        return false;
    };
    let f: unsafe extern "win64" fn(*const EntityRef16, *const GroupId16) =
        unsafe { std::mem::transmute(b + RVA_SET_PED_AS_GROUP_MEMBER) };
    unsafe { f(&ped_ref, group) };
    true
}

/// Toggles bit `0x1C` (`PED_CONFIG_FLAG_NeverLeavesGroup`) on `ped` via `PED::SET_PED_NEVER_LEAVES_GROUP` (`0x144BE1A70`).
/// Must run on script thread under `RVA_NATIVES_LOCK`.
pub unsafe fn set_ped_never_leaves_group_locked(ped: usize, group: &GroupId16, toggle: bool) -> bool {
    let b = base();
    if b == 0 || !is_ped_live(ped) || !group.is_valid() {
        return false;
    }
    let Some(ped_ref) = (unsafe { entity_to_ref16_locked(ped) }) else {
        return false;
    };
    let f: unsafe extern "win64" fn(*const EntityRef16, *const GroupId16, u8) =
        unsafe { std::mem::transmute(b + RVA_SET_PED_NEVER_LEAVES_GROUP) };
    unsafe { f(&ped_ref, group, u8::from(toggle)) };
    true
}

/// Checks whether `ped` is currently a member of `group` via `PED::IS_PED_IN_GROUP_OF` (`0x144BE7A90`).
/// `check_leader = false` checks follower membership only; `true` also matches if `ped` is leader.
/// Must run on script thread under `RVA_NATIVES_LOCK`.
pub unsafe fn is_ped_in_group_of_locked(ped: usize, group: &GroupId16, check_leader: bool) -> bool {
    let b = base();
    if b == 0 || !is_ped_live(ped) || !group.is_valid() {
        return false;
    }
    let f: unsafe extern "win64" fn(usize, *const GroupId16, u8) -> u8 =
        unsafe { std::mem::transmute(b + RVA_IS_PED_IN_GROUP_OF) };
    unsafe { f(ped, group, u8::from(check_leader)) != 0 }
}

/// Removes `ped` from its current `CPedGroup` via `PED::REMOVE_PED_FROM_GROUP` (`0x144BE5690`).
/// Must run on script thread under `RVA_NATIVES_LOCK`.
pub unsafe fn remove_ped_from_group_locked(ped: usize) -> bool {
    let b = base();
    if b == 0 || !is_ped_live(ped) {
        return false;
    }
    let Some(ped_ref) = (unsafe { entity_to_ref16_locked(ped) }) else {
        return false;
    };
    let f: unsafe extern "win64" fn(*const EntityRef16) =
        unsafe { std::mem::transmute(b + RVA_REMOVE_PED_FROM_GROUP) };
    unsafe { f(&ped_ref) };
    true
}

/// Reads `ped`'s current `CRelationshipGroup` hash via `GET_REL_GROUP` (`0x144FC0450`, `+0x10`).
pub fn ped_relationship_group_hash(ped: usize) -> Option<u32> {
    let b = base();
    if b == 0 || !is_ped_live(ped) {
        return None;
    }
    let f: unsafe extern "win64" fn(usize) -> usize =
        unsafe { std::mem::transmute(b + RVA_GET_REL_GROUP) };
    let grp = unsafe { f(ped) };
    if !is_valid_ptr(grp) {
        return None;
    }
    unsafe { rd::<u32>(grp + 0x10) }
}

/// Sets `ped`'s current (and optionally default) `CRelationshipGroup` via `0x141742AA0`.
/// Verified against GTA 6's `CPedGroup` companion setup (`0x1439A702C..0x1439A7039`).
/// Must run on script thread under `RVA_NATIVES_LOCK`.
pub unsafe fn set_ped_relationship_group_hash_locked(ped: usize, rel_hash: u32, set_default: bool) -> bool {
    let b = base();
    if b == 0 || !is_ped_live(ped) || rel_hash == 0 {
        return false;
    }
    let f: unsafe extern "win64" fn(usize, *const u32, u8) =
        unsafe { std::mem::transmute(b + RVA_SET_PED_REL_GROUP_HASH) };
    unsafe { f(ped, &rel_hash, u8::from(set_default)) };
    true
}

/// Sets or clears a `CPedConfigFlag` bit on `ped` via `0x141267370`.
/// Must run on script thread under `RVA_NATIVES_LOCK`.
pub unsafe fn set_ped_config_flag_locked(ped: usize, flag_id: u32, enable: bool) -> bool {
    let b = base();
    if b == 0 || !is_ped_live(ped) {
        return false;
    }
    let f: unsafe extern "win64" fn(usize, u32, u8) =
        unsafe { std::mem::transmute(b + RVA_SET_PED_CONFIG_FLAG) };
    unsafe { f(ped, flag_id, u8::from(enable)) };
    true
}

/// Enables or disables persistent blocking of ambient non-temporary events (fleeing, panic,
/// shock witness reactions, 911/filming phone pulls) on `ped` via GTA 6's verified
/// `CPedEventBlockingComponent::SetBlocking` (`0x140439150`, slot `source = 1`, `duration = -1.0`),
/// flushing queued non-temporary events first (`0x1409C4A90`) just like `0x144BDFF80`.
/// Preserves `CPedGroup` follow & vehicle-boarding AI. Must run on script thread under `RVA_NATIVES_LOCK`.
pub unsafe fn set_ped_blocking_non_temp_events_locked(ped: usize, block: bool) -> bool {
    let b = base();
    if b == 0 || !is_ped_live(ped) || local_player_ped() == Some(ped) {
        return false;
    }
    let Some(handle) = (unsafe { rd::<u32>(ped + ENT_HANDLE_OFF) }) else {
        return false;
    };
    if block {
        let get_intel: unsafe extern "win64" fn(u32) -> usize =
            unsafe { std::mem::transmute(b + RVA_GET_PED_INTEL_EVENTS) };
        let intel = unsafe { get_intel(handle) };
        if is_valid_ptr(intel) {
            let clear_ev: unsafe extern "win64" fn(usize, u32, u32) =
                unsafe { std::mem::transmute(b + RVA_CLEAR_PED_NON_TEMP_EVENTS) };
            unsafe { clear_ev(intel, 0, 0) };
        }
    }
    let get_blk: unsafe extern "win64" fn(u32) -> usize =
        unsafe { std::mem::transmute(b + RVA_GET_PED_EVENT_BLOCKING_COMP) };
    let comp = unsafe { get_blk(handle) };
    if !is_valid_ptr(comp) {
        return false;
    }
    let set_blk: unsafe extern "win64" fn(usize, u8, u32, f32, u8) =
        unsafe { std::mem::transmute(b + RVA_SET_PED_EVENT_BLOCKING) };
    unsafe { set_blk(comp, u8::from(block), 1, -1.0, 0) };
    true
}

/// Applies GTA 6's full native companion treatment to `ped`:
/// 1) `REL_PLAYER_ALLY` (`0xA448_EF1C`) relationship group (both current + default),
/// 2) `PED_CONFIG_FLAG_PLAYER_ALLY_COMPANION` (`222`), matching `0x1439A702C..0x1439A704E`,
/// 3) persistent `BlockNonTemporaryEvents` (`source = 1`, infinite duration) so companions never
///    flee, panic, or pull out phones to record/call 911 around the player.
/// Returns `(rel_before, rel_after, block_ok)` for runtime log verification.
pub unsafe fn configure_companion_ped_locked(ped: usize, enable_event_block: bool) -> (u32, u32, bool) {
    let before = ped_relationship_group_hash(ped).unwrap_or(0);
    unsafe {
        let _ = set_ped_relationship_group_hash_locked(ped, REL_PLAYER_ALLY_HASH, true);
        let _ = set_ped_config_flag_locked(ped, PED_CONFIG_FLAG_PLAYER_ALLY_COMPANION, true);
    }
    let block_ok = unsafe { set_ped_blocking_non_temp_events_locked(ped, enable_event_block) };
    let after = ped_relationship_group_hash(ped).unwrap_or(0);
    (before, after, block_ok)
}

/// Applies GTA 6's native Taxi/RydeMe neutral driver treatment (`d2601e252151e04b`) to a street escort
/// client: `REL_GROUP_TAXI_DRIVER` (`0x52F3_C299`, neutral to gangs & civilians and non-hostile to Lucia)
/// + persistent `BlockNonTemporaryEvents(true)` so neither the client nor nearby neighborhood gang NPCs
/// aggro when driving into a secluded area.
pub unsafe fn configure_escort_client_ped_locked(ped: usize, enable_event_block: bool) -> (u32, u32, bool) {
    let before = ped_relationship_group_hash(ped).unwrap_or(0);
    unsafe {
        let _ = set_ped_relationship_group_hash_locked(ped, REL_GROUP_TAXI_DRIVER, true);
    }
    let block_ok = unsafe { set_ped_blocking_non_temp_events_locked(ped, enable_event_block) };
    let after = ped_relationship_group_hash(ped).unwrap_or(0);
    (before, after, block_ok)
}

/// Read-only check whether `ped` currently has an active primary task of `task_id`
/// (e.g. `TASK_ID_CONTROL_MOVEMENT = 0x108`), using the exact engine lookup verified at `0x144A980C0`:
/// `GetPedIntelligence(handle)` (`0x144DA10F0`) -> `[intel + 0x650]` -> `FindTaskActiveByType(tree, task_id, 3)` (`0x144F3EA60`).
pub fn is_ped_task_active(ped: usize, task_id: u32) -> bool {
    let b = base();
    if b == 0 || !is_ped_live(ped) {
        return false;
    }
    let Some(handle) = (unsafe { rd::<u32>(ped + ENT_HANDLE_OFF) }) else {
        return false;
    };
    let get_intel: unsafe extern "win64" fn(u32) -> usize =
        unsafe { std::mem::transmute(b + RVA_GET_PED_INTELLIGENCE) };
    let intel = unsafe { get_intel(handle) };
    if !is_valid_ptr(intel) {
        return false;
    }
    let Some(tree) = (unsafe { rd::<usize>(intel + 0x650) }).filter(|&p| is_valid_ptr(p)) else {
        return false;
    };
    let find_task: unsafe extern "win64" fn(usize, u32, u32) -> usize =
        unsafe { std::mem::transmute(b + RVA_FIND_TASK_ACTIVE_BY_TYPE) };
    let task = unsafe { find_task(tree, task_id, 3) };
    if !is_valid_ptr(task) {
        return false;
    }
    let active_id = unsafe { rd::<u32>(task + 0xD0) }.unwrap_or(0) & 0x7FF;
    active_id == (task_id & 0x7FF)
}

/// Tasks `ped` to pathfind along GTA 6's navmesh to `coord` via verified native
/// `TASK_FOLLOW_NAV_MESH_TO_COORD` (`0x1444E80A0`, wrapper `0x1444C5780`, hash `0xB18F2271E4EB8ABE`, `tid=0x41`).
/// Routes cleanly around walls, furniture, doorways, and up/down stairs.
/// `timeout_ms` must be `-1` (infinite) or `> 0`; pass `DEFAULT_NAVMESH_FINAL_HEADING` (`40000.0`) for default heading.
/// Must run on script thread under `RVA_NATIVES_LOCK`.
pub unsafe fn task_follow_nav_mesh_to_coord_locked(
    ped: usize,
    coord: Vec3,
    move_speed: f32,
    timeout_ms: i32,
    stopping_range: f32,
    final_heading: f32,
) -> bool {
    let b = base();
    if b == 0 || !is_ped_live(ped) || !coord.x.is_finite() || !coord.y.is_finite() || !coord.z.is_finite() {
        return false;
    }
    let Some(ped_ref) = (unsafe { entity_to_ref16_locked(ped) }) else {
        return false;
    };
    #[repr(C, align(16))]
    struct NavMeshCoordParams {
        coord: [f32; 4],
        move_speed: f32,
        timeout_ms: i32,
        stopping_range: f32,
        final_heading: f32,
    }
    let params = NavMeshCoordParams {
        coord: [coord.x, coord.y, coord.z, 0.0],
        move_speed,
        timeout_ms: if timeout_ms == 0 { -1 } else { timeout_ms },
        stopping_range: stopping_range.max(0.25),
        final_heading,
    };
    let f: unsafe extern "win64" fn(*const EntityRef16, *const NavMeshCoordParams) =
        unsafe { std::mem::transmute(b + RVA_TASK_FOLLOW_NAV_MESH_TO_COORD) };
    unsafe { f(&ped_ref, &params) };
    true
}

/// Tasks `ped` to wander naturally along navmesh sidewalks & streets via verified native
/// `TASK_WANDER_STANDARD` (`0x1444D4DC0`, wrapper `0x1444CA840`, hash `0x503859E25F493741`).
/// Pass `heading = DEFAULT_NAVMESH_FINAL_HEADING` (`40000.0`) and `flags = 0` for natural strolling.
/// Must run on script thread under `RVA_NATIVES_LOCK`.
pub unsafe fn task_wander_standard_locked(ped: usize, heading: f32, flags: u32) -> bool {
    let b = base();
    if b == 0 || !is_ped_live(ped) {
        return false;
    }
    let Some(ped_ref) = (unsafe { entity_to_ref16_locked(ped) }) else {
        return false;
    };
    let f: unsafe extern "win64" fn(*const EntityRef16, f32, u32) =
        unsafe { std::mem::transmute(b + RVA_TASK_WANDER_STANDARD) };
    unsafe { f(&ped_ref, heading, flags) };
    true
}

/// Tasks `ped` to walk straight to world coordinate `coord` via verified native `TASK_GO_STRAIGHT_TO_COORD`
/// (`0x1444E8930`, wrapper `0x1444C53D0`, hash `0x404713338D66876C`, `tid=0x39`).
/// Must run on script thread under `RVA_NATIVES_LOCK`.
pub unsafe fn task_go_straight_to_coord_locked(
    ped: usize,
    coord: Vec3,
    move_speed: f32,
    target_heading: f32,
    dist_to_slide: f32,
) -> bool {
    let b = base();
    if b == 0 || !is_ped_live(ped) {
        return false;
    }
    let Some(ped_ref) = (unsafe { entity_to_ref16_locked(ped) }) else {
        return false;
    };
    let coord4 = AlignedVec4([coord.x, coord.y, coord.z, 0.0]);
    let f: unsafe extern "win64" fn(
        *const EntityRef16,
        f32,
        *const AlignedVec4,
        f32,
        f32,
    ) = unsafe { std::mem::transmute(b + RVA_TASK_GO_STRAIGHT_TO_COORD) };
    unsafe {
        f(&ped_ref, move_speed, &coord4, target_heading, dist_to_slide);
    }
    true
}

/// Tasks `ped` to enter `veh` (e.g. `seat = 0` front passenger, `-1` driver, `timeout_ms = 20_000`,
/// `move_speed = 1.0`, `flags = 0x41`) via GTA 6's real `TASK::TASK_ENTER_VEHICLE` (`0x145803700`,
/// wrapper `0x144BFA020`, `tid = 0x30`, verified from Taxi/RydeMe `d2601e252151e04b`).
/// Must run on the script thread under `RVA_NATIVES_LOCK`.
pub unsafe fn task_enter_vehicle_locked(
    ped: usize,
    veh: usize,
    timeout_ms: i32,
    seat: i32,
    move_speed: f32,
    flags: u32,
) -> bool {
    let b = base();
    if b == 0 || !is_ped_live(ped) || !is_vehicle_live(veh) {
        return false;
    }
    let Some(ped_ref) = (unsafe { entity_to_ref16_locked(ped) }) else { return false };
    let Some(veh_ref) = (unsafe { entity_ptr_to_ref16_locked(veh) }) else { return false };
    // `0x1458037DC` rejects `timeout <= 0 && timeout != -1`; normalize 0 or invalid negatives to -1.
    let safe_timeout = if timeout_ms <= 0 { -1 } else { timeout_ms };
    let f: unsafe extern "win64" fn(
        *const EntityRef16,
        *const EntityRef16,
        i32,
        i32,
        f32,
        u32,
    ) = unsafe { std::mem::transmute(b + RVA_TASK_ENTER_VEHICLE) };
    unsafe { f(&ped_ref, &veh_ref, safe_timeout, seat, move_speed, flags) };
    true
}

/// Sets a `CVehicleLockComponent` bitflag (`0x0214_6120`, wrapper `0x4bf95f0`).
/// Taxi/RydeMe sets `flag_id = 44 (0x2C), enabled = true` for passenger-ride boarding.
pub unsafe fn set_vehicle_lock_flag_locked(veh: usize, flag_id: u32, enabled: bool) -> bool {
    let b = base();
    if b == 0 || !is_vehicle_live(veh) {
        return false;
    }
    let Some(veh_ref) = (unsafe { entity_ptr_to_ref16_locked(veh) }) else { return false };
    let f: unsafe extern "win64" fn(*const EntityRef16, u32, u8) =
        unsafe { std::mem::transmute(b + RVA_SET_VEH_LOCK_FLAG) };
    unsafe { f(&veh_ref, flag_id, u8::from(enabled)) };
    true
}

/// Sets or clears `SET_VEHICLE_EXCLUSIVE_DRIVER(veh, driver, slot)` (`0x04A9_D860`, wrapper `0x4a931d0`).
/// Pass `driver = None` to clear the exclusive driver slot on cleanup.
pub unsafe fn set_vehicle_exclusive_driver_locked(
    veh: usize,
    driver: Option<usize>,
    slot: u32,
) -> bool {
    let b = base();
    if b == 0 || !is_vehicle_live(veh) || slot > 1 {
        return false;
    }
    let Some(veh_ref) = (unsafe { entity_ptr_to_ref16_locked(veh) }) else { return false };
    let drv_ref = match driver {
        Some(ped) if is_ped_live(ped) => match unsafe { entity_to_ref16_locked(ped) } {
            Some(r) => r,
            None => return false,
        },
        _ => EntityRef16([0, 0]),
    };
    let f: unsafe extern "win64" fn(*const EntityRef16, *const EntityRef16, u32) =
        unsafe { std::mem::transmute(b + RVA_SET_VEH_EXCLUSIVE_DRIVER) };
    unsafe { f(&veh_ref, &drv_ref, slot) };
    true
}

/// Sets `SET_VEHICLE_INDIVIDUAL_DOORS_LOCKED(veh, door, lock_state)` (`0x05E8_B5C0`, wrapper `0x4a93910`).
/// `door`: `0` driver, `1` front passenger, `2` rear left, `3` rear right. `lock_state`: `1` unlocked, `2` locked.
pub unsafe fn set_vehicle_individual_door_lock_locked(
    veh: usize,
    door: u32,
    lock_state: u32,
) -> bool {
    let b = base();
    if b == 0 || !is_vehicle_live(veh) {
        return false;
    }
    let Some(veh_ref) = (unsafe { entity_ptr_to_ref16_locked(veh) }) else { return false };
    let f: unsafe extern "win64" fn(*const EntityRef16, u32, u32) =
        unsafe { std::mem::transmute(b + RVA_SET_VEH_INDIVIDUAL_DOOR_LOCK) };
    unsafe { f(&veh_ref, door, lock_state) };
    true
}

/// Sets the Taxi/RydeMe player passenger-ride option flag (`0x0214_46D0`, wrapper `0x4bd8e60`,
/// called as `(player, 3, 1, 1)` in `d2601e252151e04b` `0x3d4dff`).
pub unsafe fn set_ped_passenger_opt_locked(ped: usize, bit: u32, enabled: bool, slot: u8) -> bool {
    let b = base();
    if b == 0 || !is_ped_live(ped) {
        return false;
    }
    let Some(ped_ref) = (unsafe { entity_to_ref16_locked(ped) }) else { return false };
    let f: unsafe extern "win64" fn(*const EntityRef16, u32, u8, u8) =
        unsafe { std::mem::transmute(b + RVA_SET_PED_PASSENGER_OPT) };
    unsafe { f(&ped_ref, bit, u8::from(enabled), slot) };
    true
}

/// Tasks `ped` to exit `veh` (`flags = 0` normal exit) via verified native `TASK_LEAVE_VEHICLE`
/// (`0x1444E1EA0` -> `0x1444E1F00`, `tid=0x35`, called by `0x1444C74A0` & `TASK_EVERYONE_LEAVE_VEHICLE` `0x1444E9827`).
pub unsafe fn task_leave_vehicle_locked(ped: usize, veh: usize, flags: u32) -> bool {
    let b = base();
    if b == 0 || !is_ped_live(ped) || !is_vehicle_live(veh) {
        return false;
    }
    let Some(ped_ref) = (unsafe { entity_to_ref16_locked(ped) }) else { return false };
    let Some(veh_ref) = (unsafe { entity_ptr_to_ref16_locked(veh) }) else { return false };
    let zero_pos = AlignedVec4([0.0; 4]);
    let f: unsafe extern "win64" fn(
        *const EntityRef16,
        *const EntityRef16,
        u32,
        *const AlignedVec4,
        u64,
        u32,
    ) = unsafe { std::mem::transmute(b + RVA_TASK_LEAVE_VEHICLE) };
    unsafe { f(&ped_ref, &veh_ref, flags, &zero_pos, 0, 0) };
    true
}

/// Creates a live native GTA 6 coordinate blip via `CBlipManager::Create` (`0x00C1_C150`), sets sprite & label.
/// Returns the native `blip_id` (`!= 0` on success). Must run on script thread under `RVA_NATIVES_LOCK`.
pub unsafe fn create_native_blip_at_coords_locked(
    pos: Vec3,
    style_hash: u32,
    sprite_hash: u32,
    label: &str,
) -> i32 {
    let b = base();
    if b == 0 || !pos.x.is_finite() || !pos.y.is_finite() || !pos.z.is_finite() || style_hash == 0 {
        return 0;
    }
    unsafe {
        let get_mgr: unsafe extern "win64" fn() -> usize = std::mem::transmute(b + RVA_BLIP_GET_MGR);
        let mgr = get_mgr();
        if !is_valid_ptr(mgr) {
            return 0;
        }
        let alloc: unsafe extern "win64" fn(usize) -> usize = std::mem::transmute(b + RVA_GAME_ALLOC);
        let coord_src = alloc(0x20);
        if !is_valid_ptr(coord_src) {
            return 0;
        }
        wr::<usize>(coord_src, b + RVA_BLIP_COORD_SRC_VTABLE);
        wr::<u16>(coord_src + 0x08, 0x0168);
        wr::<[f32; 4]>(coord_src + 0x10, [pos.x, pos.y, pos.z, 0.0]);

        let mut holder = coord_src;
        let create_fn: unsafe extern "win64" fn(usize, u32, *mut usize) -> usize =
            std::mem::transmute(b + RVA_BLIP_CREATE);
        let cblip = create_fn(mgr, style_hash, &mut holder);

        if is_valid_ptr(holder) {
            if let Some(vt) = rd::<usize>(holder) {
                if let Some(dtor) = rd::<usize>(vt + 0x20) {
                    if is_valid_ptr(dtor) {
                        let dtor_fn: unsafe extern "win64" fn(usize, u32) = std::mem::transmute(dtor);
                        dtor_fn(holder, 1);
                    }
                }
            }
        }
        if !is_valid_ptr(cblip) {
            return 0;
        }
        let blip_id = rd::<i32>(cblip + 0x140).unwrap_or(0);
        if blip_id == 0 {
            return 0;
        }
        if sprite_hash != 0 {
            let set_sprite: unsafe extern "win64" fn(usize, u32, u8) =
                std::mem::transmute(b + RVA_BLIP_SET_SPRITE);
            set_sprite(cblip, sprite_hash, 1);
        }
        if !label.is_empty() {
            if let Ok(clabel) = std::ffi::CString::new(label.replace('\0', "")) {
                #[repr(C, align(16))]
                struct BlipNameBuf([u8; 0x30]);
                let mut buf = BlipNameBuf([0u8; 0x30]);
                let make_str: unsafe extern "win64" fn(*mut u8, *const i8, u8) =
                    std::mem::transmute(b + RVA_BLIP_MAKE_STR);
                let set_name: unsafe extern "win64" fn(usize, *const u8) =
                    std::mem::transmute(b + RVA_BLIP_SET_NAME);
                let free_str: unsafe extern "win64" fn(*mut u8) =
                    std::mem::transmute(b + RVA_BLIP_FREE_STR);
                make_str(buf.0.as_mut_ptr(), clabel.as_ptr(), 1);
                set_name(cblip, buf.0.as_ptr());
                free_str(buf.0.as_mut_ptr());
            }
        }
        blip_id
    }
}

/// Updates an existing native GTA 6 coordinate blip (`0x044E_F2D0`).
pub unsafe fn set_native_blip_coords_locked(blip_id: i32, pos: Vec3) {
    let b = base();
    if b == 0 || blip_id == 0 || !pos.x.is_finite() || !pos.y.is_finite() || !pos.z.is_finite() {
        return;
    }
    let v = AlignedVec4([pos.x, pos.y, pos.z, 0.0]);
    let f: unsafe extern "win64" fn(i32, *const AlignedVec4) =
        unsafe { std::mem::transmute(b + RVA_BLIP_SET_COORDS) };
    unsafe { f(blip_id, &v) };
}

/// Applies a modifier hash (e.g. `0x17A6_64B2` GPS route highlight) to a native blip (`0x00C1_BB10`).
pub unsafe fn add_native_blip_modifier_locked(blip_id: i32, modifier_hash: u32) {
    let b = base();
    if b == 0 || blip_id == 0 || modifier_hash == 0 {
        return;
    }
    unsafe {
        let get_blip: unsafe extern "win64" fn(i32) -> usize = std::mem::transmute(b + RVA_BLIP_FROM_HANDLE);
        let cblip = get_blip(blip_id);
        if !is_valid_ptr(cblip) {
            return;
        }
        let add_mod: unsafe extern "win64" fn(usize, u32) = std::mem::transmute(b + RVA_BLIP_ADD_MODIFIER);
        add_mod(cblip, modifier_hash);
    }
}

/// Sets or clears GTA 6's native minimap GPS focus blip (`0x022D_DFD0`, pass `0` to clear).
pub unsafe fn set_native_gps_blip_locked(blip_id: i32) {
    let b = base();
    if b == 0 {
        return;
    }
    let Some(gps_mgr) = (unsafe { rd::<usize>(b + RVA_GPS_MGR_PTR) }) else { return };
    if !is_valid_ptr(gps_mgr) {
        return;
    }
    let f: unsafe extern "win64" fn(usize, i32) =
        unsafe { std::mem::transmute(b + RVA_GPS_SET_BLIP) };
    unsafe { f(gps_mgr, blip_id) };
}

/// Activates GTA 6's native Slot 1 GPS road route onto a live `blip_id` (`MAP::SET_BLIP_ROUTE` `0x02D1_EC70`).
pub unsafe fn set_native_blip_route_locked(blip_id: i32) -> bool {
    let b = base();
    if b == 0 || blip_id == 0 {
        return false;
    }
    let f: unsafe extern "win64" fn(*const i32, u32) =
        unsafe { std::mem::transmute(b + RVA_MAP_SET_BLIP_ROUTE) };
    unsafe { f(&blip_id, GPS_ROUTE_COLOR_MISSION) };
    true
}

/// Clears GTA 6's Slot 1 GPS road route (`CGpsManager::ClearRoute(mgr, 1)` `0x02A7_8F40`).
pub unsafe fn clear_native_blip_route_locked() {
    let b = base();
    if b == 0 {
        return;
    }
    let Some(mgr) = (unsafe { rd::<usize>(b + RVA_GPS_ROUTE_MGR_PTR) }) else { return };
    if !is_valid_ptr(mgr) {
        return;
    }
    let f: unsafe extern "win64" fn(usize, i32) =
        unsafe { std::mem::transmute(b + RVA_GPS_CLEAR_ROUTE) };
    unsafe { f(mgr, 1) };
}

/// Destroys a native GTA 6 blip cleanly (`CBlipManager::Destroy` `0x001F_13D0`).
pub unsafe fn remove_native_blip_locked(blip_id: i32) {
    let b = base();
    if b == 0 || blip_id == 0 {
        return;
    }
    unsafe {
        let get_mgr: unsafe extern "win64" fn() -> usize = std::mem::transmute(b + RVA_BLIP_GET_MGR);
        let mgr = get_mgr();
        if !is_valid_ptr(mgr) {
            return;
        }
        let destroy: unsafe extern "win64" fn(usize, i32, u8) = std::mem::transmute(b + RVA_BLIP_DESTROY);
        destroy(mgr, blip_id, 0);
    }
}

// ============================================================================
// Real GTA 6 Player Cash Inspection & Deduction (`CInventory::RemoveItemAutoResolve`)
// ============================================================================

/// Snapshot of the local player's real spendable GTA 6 Green Wallet cash (`0x96F2_DE61`) and total cash.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LiveCashSnapshot {
    pub total: i64,
    pub is_sp_inv: bool,
    pub sp_96f2: i64,
}

/// Outcome of requesting a real GTA 6 `CInventory::RemoveItemAutoResolve` cash spend.
#[derive(Clone, Copy, Debug)]
pub struct CashDeductResult {
    pub before: LiveCashSnapshot,
    pub after_immediate: LiveCashSnapshot,
    pub requested_usd: u32,
    pub deducted_usd: i64,
    pub op_id: u32,
}

/// Computes the exact dollar amount to remove from the player's wallet, clamping cleanly to available
/// spendable Green Wallet cash so the wallet never goes negative.
#[inline]
pub fn compute_cash_deduction(rate_usd: u32, wallet_cash: i64) -> i64 {
    if rate_usd == 0 || wallet_cash <= 0 {
        0
    } else {
        (rate_usd as i64).min(wallet_cash)
    }
}

unsafe fn get_ped_or_local_inventory_locked(ped: usize) -> Option<usize> {
    let b = base();
    if b == 0 || !is_valid_ptr(ped) {
        return None;
    }
    let handle = unsafe { rd::<u32>(ped + ENT_HANDLE_OFF)? };
    let get_ped_inv: unsafe extern "win64" fn(u32) -> usize =
        unsafe { std::mem::transmute(b + RVA_GET_PED_INVENTORY) };
    let mut inv = unsafe { get_ped_inv(handle) };
    if !is_valid_ptr(inv) {
        let get_local_inv: unsafe extern "win64" fn() -> usize =
            unsafe { std::mem::transmute(b + RVA_GET_LOCAL_INVENTORY) };
        inv = unsafe { get_local_inv() };
    }
    is_valid_ptr(inv).then_some(inv)
}

unsafe fn item_def_mgr_find_locked(item_hash: u32) -> Option<usize> {
    let b = base();
    if b == 0 || item_hash == 0 {
        return None;
    }
    let db = unsafe { rd::<usize>(b + RVA_ITEM_DEF_DB_PTR)? };
    if !is_valid_ptr(db) {
        return None;
    }
    let find_fn: unsafe extern "win64" fn(usize, u32) -> usize =
        unsafe { std::mem::transmute(b + RVA_ITEM_DEF_MGR_FIND) };
    let def = unsafe { find_fn(db, item_hash) };
    is_valid_ptr(def).then_some(def)
}

/// Reads the local player's real spendable GTA 6 cash balances (`0x00B7_CA30`, `0x00B7_CB20`,
/// `0x00B1_EF00`). Must be called on the script thread under `RVA_NATIVES_LOCK`.
pub unsafe fn snapshot_player_cash_locked() -> Option<LiveCashSnapshot> {
    let b = base();
    if b == 0 {
        return None;
    }
    let inv = local_player_ped()
        .and_then(|ped| unsafe { get_ped_or_local_inventory_locked(ped) })
        .or_else(|| {
            let get_inv: unsafe extern "win64" fn() -> usize =
                unsafe { std::mem::transmute(b + RVA_GET_LOCAL_INVENTORY) };
            let p = unsafe { get_inv() };
            is_valid_ptr(p).then_some(p)
        })?;
    let get_total: unsafe extern "win64" fn() -> i64 =
        unsafe { std::mem::transmute(b + RVA_GET_TOTAL_CASH) };
    let is_sp_fn: unsafe extern "win64" fn(usize) -> u8 =
        unsafe { std::mem::transmute(b + RVA_IS_SP_CURRENCY_INV) };
    let get_bal: unsafe extern "win64" fn(usize, u32, u32) -> i64 =
        unsafe { std::mem::transmute(b + RVA_GET_CURRENCY_BALANCE) };
    Some(LiveCashSnapshot {
        total: unsafe { get_total() },
        is_sp_inv: unsafe { is_sp_fn(inv) } != 0,
        sp_96f2: unsafe { get_bal(inv, HASH_CURRENCY_CAT, HASH_SP_CASH_96F2) },
    })
}

/// Fires GTA 6's native HUD cash refresh (`0x05B7_6B10` + `0x05A8_20C0`) so the top-right cash
/// counter reflects the updated wallet balance immediately. Script thread only.
pub unsafe fn refresh_native_hud_cash_locked() {
    let b = base();
    if b == 0 {
        return;
    }
    let refresh_all: unsafe extern "win64" fn() =
        unsafe { std::mem::transmute(b + RVA_HUD_REFRESH_ALL_CASH) };
    unsafe { refresh_all() };
    if let Some(inv) = local_player_ped().and_then(|ped| unsafe { get_ped_or_local_inventory_locked(ped) }) {
        let sync_hud: unsafe extern "win64" fn(usize) =
            unsafe { std::mem::transmute(b + RVA_HUD_SYNC_CASH) };
        unsafe { sync_hud(inv) };
    }
}

/// Removes up to `amount_usd` of real spendable cash from Jason's GTA 6 Green Wallet (`0x96F2_DE61`)
/// via Rockstar's native `CInventory::RemoveItemAutoResolve` (`0x02EC_18F0`), clamping cleanly to
/// available wallet cash and refreshing the native HUD.
/// Must be called on the script thread under `RVA_NATIVES_LOCK`.
pub unsafe fn remove_player_cash_locked(amount_usd: u32) -> Option<CashDeductResult> {
    let b = base();
    if b == 0 || amount_usd == 0 {
        return None;
    }
    let ped = local_player_ped()?;
    let before = unsafe { snapshot_player_cash_locked()? };
    let deduct = compute_cash_deduction(amount_usd, before.sp_96f2);
    if deduct <= 0 {
        tracing::info!(
            "intimacy[cash]: skipping deduction of ${amount_usd} — Wallet_96F2DE61=${} (total=${}, is_sp={})",
            before.sp_96f2,
            before.total,
            before.is_sp_inv
        );
        return Some(CashDeductResult {
            before,
            after_immediate: before,
            requested_usd: amount_usd,
            deducted_usd: 0,
            op_id: 0,
        });
    }
    let Some(_) = (unsafe { item_def_mgr_find_locked(HASH_CURRENCY_CAT) }) else {
        tracing::warn!("intimacy[cash]: g_ItemDefDB lookup failed for HASH_CURRENCY_CAT (0x{HASH_CURRENCY_CAT:08X})");
        return None;
    };
    let inv = unsafe { get_ped_or_local_inventory_locked(ped)? };
    let mut out_op_id: u32 = 0;
    let flag: u8 = 0;
    let remove_auto: unsafe extern "win64" fn(usize, *mut u32, u32, i64, u32, u32, *const u8, u32) =
        unsafe { std::mem::transmute(b + RVA_INV_REMOVE_ITEM_AUTO) };
    unsafe {
        remove_auto(
            inv,
            &mut out_op_id,
            HASH_CURRENCY_CAT,
            deduct,
            INV_REMOVE_CONTAINER_FILTER,
            INV_REMOVE_REASON_SPEND,
            &flag,
            0,
        );
        refresh_native_hud_cash_locked();
    }
    let after_immediate = unsafe { snapshot_player_cash_locked() }.unwrap_or(before);
    tracing::info!(
        "intimacy[cash]: RemoveItemAutoResolve(0x02EC_18F0) inv={inv:#x} req=${amount_usd} deduct=${deduct} op_id=0x{out_op_id:08X} Wallet {} -> {} total {} -> {} is_sp={}",
        before.sp_96f2,
        after_immediate.sp_96f2,
        before.total,
        after_immediate.total,
        before.is_sp_inv,
    );
    Some(CashDeductResult {
        before,
        after_immediate,
        requested_usd: amount_usd,
        deducted_usd: deduct,
        op_id: out_op_id,
    })
}

// ============================================================================
// Native Per-Frame Gameplay Control Lock (`CControl::Update` -> `CControlInputMap::DisableAll`)
// Verified directly from `CControl::Update` (`0x142232FF0`), `CControl::DisableAllInputs`
// (`0x142233910`), `CControlInputMap::DisableAll` (`0x140008E10`), and `EnableInput` (`0x141ACAC90`).
// ============================================================================

/// `CControlMgr::UpdateIdleCheck()` (`0x14085EA30`, called at `0x14085E819` right after
/// `CControl::Update()` `0x142232FF0` and VODKA/LARP's `native_actions` hook finish — BEFORE
/// Weapon Wheel, Cellphone, HUD, Camera, Movement, or `scrThread` read any input!).
pub const RVA_CONTROL_UPDATE: usize = 0x0085_EA30;
pub const ENTRY_CONTROL_UPDATE: &[u8] = &[0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x38];

/// `g_Control.m_InputMap` (`0x14AB778D0 + 0x2C0 = 0x14AB77B90`, verified at `0x1422330EC`).
const RVA_G_CONTROL_INPUT_MAP: usize = 0x0AB7_7B90;

const RVA_GET_MAIN_CONTROL: usize = 0x00A3_35D0;
const ENTRY_GET_MAIN_CONTROL: &[u8] = &[0x85, 0xC9, 0x75, 0x07, 0x31, 0xC9, 0xE9, 0x15, 0x00, 0x00];

const RVA_CTRL_DISABLE_ALL: usize = 0x0000_8E10;
const ENTRY_CTRL_DISABLE_ALL: &[u8] = &[0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x20];

const RVA_CTRL_ENABLE_INPUT: usize = 0x01AC_AC90;
const ENTRY_CTRL_ENABLE_INPUT: &[u8] = &[0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x8D, 0x71, 0x08];

const RVA_CTRL_MUTEX_LOCK: usize = 0x0000_4B40;
const RVA_CTRL_MUTEX_UNLOCK: usize = 0x04D9_DAB0;

const RVA_CTRL_GET_ENTRY: usize = 0x0501_BDD0;
const ENTRY_CTRL_GET_ENTRY: &[u8] = &[0x66, 0x45, 0x85, 0xC0, 0x48, 0x89, 0xC8, 0x0F, 0x95, 0xC1];

const RVA_CTRL_DISABLE_INNER: usize = 0x0198_C900;
const ENTRY_CTRL_DISABLE_INNER: &[u8] = &[0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x30, 0x48, 0x89, 0xCE];

const RVA_CTRL_HASH_TO_INPUT: usize = 0x00B1_B050;
const ENTRY_CTRL_HASH_TO_INPUT: &[u8] = &[0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x28, 0x48];

const RVA_TIMER_PAUSE_COUNTS: usize = 0x0744_62F0;

/// Rockstar's full control-disable reason bitmask (`0x46 | 1`, verified at `0x1408788CB` & `0x142233121`).
const CTRL_DISABLE_ALL_REASON: u32 = 0x47;

/// True when GTA 6's `fwTimer` has any active pause request (Pause Menu, Map, Mod Settings, etc.).
/// Verified directly in `fwTimer::Update` (`0x1422264FB` / `0x142226571`).
pub fn is_game_paused() -> bool {
    let b = base();
    b != 0 && unsafe { rd::<u64>(b + RVA_TIMER_PAUSE_COUNTS) }.unwrap_or(0) != 0
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlLockMode {
    /// Active VISF scene: lock ALL 600+ inputs in `g_Control` via `CControlInputMap::DisableAll`
    /// (`0x140008E10`), then immediately re-enable ONLY `INPUT_FRONTEND_PAUSE` (+ alternate) so
    /// Start/Esc always opens Pause Menu. Automatically yields when `is_game_paused()`.
    FullScene,
    /// Standing near Mandy/escort with combo crib prompts: suppress ONLY the conflicting gameplay
    /// inputs for each active controller/KB+M modifier (`disable_related = 0` so `CUiPrompt`,
    /// XInput combos, and KB+M combos still read cleanly; empty = no suppression for singular binds).
    CribModifiers {
        pad_mask: u32,
        kb_mods: crate::keybinds::KbModSet,
    },
}

static LOGGED_SCENE_LOCK: AtomicBool = AtomicBool::new(false);

/// Disables GTA 6 gameplay controls on `g_Control` (`0x14AB778D0`) right at the end of
/// `CControl::Update` (`0x142232FF0`) — BEFORE Weapon Wheel, Cellphone, HUD, Camera, Movement,
/// or `scrThread` read any input for the current frame. Bypasses `Classic Mode`'s combat-unlock
/// hooks on `0x144BED290`/`0x14198C8A0`/`0x140E77590` cleanly and yields whenever Pause Menu is open.
pub unsafe fn lock_gameplay_controls_for_frame(mode: ControlLockMode) {
    if is_game_paused() {
        return;
    }
    let b = base();
    if b == 0 {
        return;
    }
    let map = b + RVA_G_CONTROL_INPUT_MAP;
    let hash_to_input: unsafe extern "win64" fn(usize, *mut [u8; 4], u32) =
        unsafe { std::mem::transmute(b + RVA_CTRL_HASH_TO_INPUT) };

    if mode == ControlLockMode::FullScene {
        let num_inputs = unsafe { rd::<u32>(map + 0x44) }.unwrap_or(0);
        let disable_all: unsafe extern "win64" fn(usize, *const u32) =
            unsafe { std::mem::transmute(b + RVA_CTRL_DISABLE_ALL) };
        let enable_input: unsafe extern "win64" fn(usize, *const [u8; 4]) =
            unsafe { std::mem::transmute(b + RVA_CTRL_ENABLE_INPUT) };

        let reason: u32 = CTRL_DISABLE_ALL_REASON;
        unsafe { disable_all(map, &reason) };

        // Keep Pause Menu (Start / Esc) unlocked even while all gameplay/HUD/phone/wheel inputs are locked.
        let mut pause_enabled = 0usize;
        for name in ["INPUT_FRONTEND_PAUSE", "INPUT_FRONTEND_PAUSE_ALTERNATE"] {
            let mut out = [0u8; 4];
            unsafe { hash_to_input(map, &mut out, crate::math::joaat32(name)) };
            let id = u16::from_le_bytes([out[0], out[1]]);
            if id != 0 && out[2] != 0 {
                out[3] = 0;
                unsafe { enable_input(map, &out) };
                pause_enabled += 1;
            }
        }

        if !LOGGED_SCENE_LOCK.swap(true, Ordering::Relaxed) {
            tracing::info!(
                "intimacy: CControlInputMap::DisableAll locked all {num_inputs} inputs on g_Control (re-enabled {pause_enabled} Pause Menu inputs)"
            );
        }
        return;
    }

    let ControlLockMode::CribModifiers { pad_mask, kb_mods } = mode else { return };
    if pad_mask == 0 && kb_mods.is_empty() {
        return;
    }

    // Resolve all target inputs BEFORE locking `map + 0x08` (`hash_to_input` takes the mutex internally!).
    const PAD_MOD_SUPPRESSIONS: &[(u32, &str)] = &[
        (crate::gamepad::BTN_LB, "INPUT_OPEN_WHEEL_MENU"),
        (crate::gamepad::BTN_RB, "INPUT_COVER"),
        (crate::gamepad::BTN_LT, "INPUT_AIM"),
        (crate::gamepad::BTN_RT, "INPUT_ATTACK"),
        (crate::gamepad::BTN_RT, "INPUT_MELEE_ATTACK_LIGHT"),
        (crate::gamepad::BTN_LTHUMB, "INPUT_DUCK"),
        (crate::gamepad::BTN_RTHUMB, "INPUT_LOOK_BEHIND"),
        (crate::gamepad::BTN_DPAD_UP, "INPUT_PHONE"),
        (crate::gamepad::BTN_BACK, "INPUT_NEXT_CAMERA"),
    ];
    const KB_MOD_SUPPRESSIONS: &[(i32, &str)] = &[
        (0x09, "INPUT_OPEN_WHEEL_MENU"), // Tab
        (crate::keybinds::VK_RBUTTON, "INPUT_AIM"),
        (crate::keybinds::VK_LBUTTON, "INPUT_ATTACK"),
        (crate::keybinds::VK_LBUTTON, "INPUT_MELEE_ATTACK_LIGHT"),
        (crate::keybinds::VK_CONTROL, "INPUT_DUCK"),
        (crate::keybinds::VK_SHIFT, "INPUT_SPRINT"),
        (crate::keybinds::VK_MENU, "INPUT_CHARACTER_WHEEL"),
        (b'Q' as i32, "INPUT_COVER"),
        (b'C' as i32, "INPUT_LOOK_BEHIND"),
        (b'V' as i32, "INPUT_NEXT_CAMERA"),
        (b'R' as i32, "INPUT_RELOAD"),
        (b'R' as i32, "INPUT_MELEE_ATTACK_LIGHT"),
        (b'F' as i32, "INPUT_ENTER"),
        (0x20, "INPUT_JUMP"), // Space
    ];
    let mut resolved = [(0u16, 0u8); 24];
    let mut resolved_len = 0usize;
    let mut push_target = |target_name: &str| {
        if resolved_len >= resolved.len() {
            return;
        }
        let mut out = [0u8; 4];
        unsafe { hash_to_input(map, &mut out, crate::math::joaat32(target_name)) };
        let id = u16::from_le_bytes([out[0], out[1]]);
        let flag = out[2];
        if id != 0 && flag != 0 && !resolved[..resolved_len].contains(&(id, flag)) {
            resolved[resolved_len] = (id, flag);
            resolved_len += 1;
        }
    };
    for &(btn_bit, target_name) in PAD_MOD_SUPPRESSIONS {
        if (pad_mask & btn_bit) != 0 {
            push_target(target_name);
        }
    }
    let kb_slice = kb_mods.as_slice();
    for &(vk, target_name) in KB_MOD_SUPPRESSIONS {
        if kb_slice.contains(&vk) {
            push_target(target_name);
        }
    }
    if resolved_len == 0 {
        return;
    }

    // Crib single-input suppression (`disable_related = 0` so combos still read cleanly).
    let Some(entries_table) = (unsafe { rd::<usize>(map + 0x48) }) else { return };
    if !is_valid_ptr(entries_table) {
        return;
    }
    let active_slot = unsafe { rd::<u8>(map + 0x2785) }.unwrap_or(0);

    let lock_fn: unsafe extern "win64" fn(usize) =
        unsafe { std::mem::transmute(b + RVA_CTRL_MUTEX_LOCK) };
    let unlock_fn: unsafe extern "win64" fn(usize) =
        unsafe { std::mem::transmute(b + RVA_CTRL_MUTEX_UNLOCK) };
    let get_entry: unsafe extern "win64" fn(usize, u8, u16, u8) -> usize =
        unsafe { std::mem::transmute(b + RVA_CTRL_GET_ENTRY) };
    let disable_inner: unsafe extern "win64" fn(usize, usize, *const u32, u8) =
        unsafe { std::mem::transmute(b + RVA_CTRL_DISABLE_INNER) };

    let mutex = map + 0x08;
    let reason: u32 = CTRL_DISABLE_ALL_REASON;
    unsafe {
        lock_fn(mutex);
        for &(id, flag) in &resolved[..resolved_len] {
            let entry = get_entry(entries_table, active_slot, id, flag);
            if is_valid_ptr(entry) {
                disable_inner(map, entry, &reason, 0);
            }
        }
        unlock_fn(mutex);
    }
}

// ============================================================================
// Real GTA 6 Cash Payout (`CInventory::AddItemAutoResolve`), Native Mission
// Objective Bar (`uiObjectivesDataProvider`), Anim Dict Streaming & Playback
// (`TASK_SCRIPTED_ANIMATION`), and NPC Vehicle Driving / Parking Tasks
// ============================================================================

/// Outcome of crediting real persisted Green Wallet cash (`0x96F2_DE61`) via `CInventory::AddItemAutoResolve`.
#[derive(Clone, Copy, Debug)]
pub struct CashAddResult {
    pub before: LiveCashSnapshot,
    pub after_immediate: LiveCashSnapshot,
    pub requested_usd: u32,
    pub op_id: u32,
}

/// Credits `amount_usd` of real persisted spendable cash into the local player's GTA 6 Green Wallet
/// (`0x96F2_DE61`) via `CInventory::AddItemAutoResolve` (`0x02EC_47E0`) and triggers the native HUD
/// cash refresh (`0x05B7_6B10` + `0x05A8_20C0`). Must be called on the script thread under `RVA_NATIVES_LOCK`.
pub unsafe fn add_player_cash_locked(amount_usd: u32) -> Option<CashAddResult> {
    let b = base();
    if b == 0 || amount_usd == 0 {
        return None;
    }
    let ped = local_player_ped()?;
    let before = unsafe { snapshot_player_cash_locked()? };
    let Some(_) = (unsafe { item_def_mgr_find_locked(HASH_CURRENCY_CAT) }) else {
        tracing::warn!(
            "intimacy[cash]: g_ItemDefDB lookup failed for HASH_CURRENCY_CAT (0x{HASH_CURRENCY_CAT:08X})"
        );
        return None;
    };
    let inv = unsafe { get_ped_or_local_inventory_locked(ped)? };
    let mut out_op_id: u32 = 0;
    let flag: u8 = 0;
    let add_auto: unsafe extern "win64" fn(usize, *mut u32, u32, i64, u32, *const u8) =
        unsafe { std::mem::transmute(b + RVA_INV_ADD_ITEM_AUTO) };
    unsafe {
        add_auto(
            inv,
            &mut out_op_id,
            HASH_CURRENCY_CAT,
            amount_usd as i64,
            INV_GRANT_REASON_DEFAULT,
            &flag,
        );
        refresh_native_hud_cash_locked();
    }
    let after_immediate = unsafe { snapshot_player_cash_locked() }.unwrap_or(before);
    tracing::info!(
        "intimacy[cash]: AddItemAutoResolve(0x02EC_47E0) inv={inv:#x} +${amount_usd} op_id=0x{out_op_id:08X} Wallet {} -> {} total {} -> {} is_sp={}",
        before.sp_96f2,
        after_immediate.sp_96f2,
        before.total,
        after_immediate.total,
        before.is_sp_inv,
    );
    Some(CashAddResult {
        before,
        after_immediate,
        requested_usd: amount_usd,
        op_id: out_op_id,
    })
}

/// Sets and displays GTA 6's real bottom-center mission objective text (`HUD_OBJECTIVE_TEXT`) via
/// `uiObjectivesDataProvider` (`0x09E2_4DE8`). Supports native rich-text color tags (`~COLOR_MISSION_SIDE~...~s~`).
pub fn set_native_objective_text(text: &str, duration_ms: u32) -> bool {
    let b = base();
    if b == 0 || text.is_empty() {
        return false;
    }
    let Some(provider) = (unsafe { rd::<usize>(b + RVA_OBJ_PROVIDER_PTR) }).filter(|&p| is_valid_ptr(p)) else {
        return false;
    };
    let Some(aux_ptr) = (unsafe { rd::<usize>(b + RVA_UIFEED_TYPE4_AUX_PTR) }) else {
        return false;
    };
    if !is_valid_ptr(aux_ptr) {
        return false;
    }
    let Ok(ctext) = std::ffi::CString::new(text.replace('\0', "")) else {
        return false;
    };
    let clamped_ms = duration_ms.clamp(3_000, 120_000);
    unsafe {
        let set_str: unsafe extern "win64" fn(usize, *const i8) =
            std::mem::transmute(b + RVA_OBJ_SET_STRING);
        let set_cached: unsafe extern "win64" fn(usize, *const i8) =
            std::mem::transmute(b + RVA_OBJ_SET_CACHED);
        let show_obj: unsafe extern "win64" fn(usize, u32) =
            std::mem::transmute(b + RVA_OBJ_SHOW);
        set_str(provider, ctext.as_ptr());
        set_cached(provider, ctext.as_ptr());
        show_obj(provider, clamped_ms);
    }
    true
}

/// Hides and clears GTA 6's real bottom-center mission objective bar (`uiObjectivesDataProvider`).
pub fn clear_native_objective_text() {
    let b = base();
    if b == 0 {
        return;
    }
    let Some(provider) = (unsafe { rd::<usize>(b + RVA_OBJ_PROVIDER_PTR) }).filter(|&p| is_valid_ptr(p)) else {
        return;
    };
    unsafe {
        let hide_fn: unsafe extern "win64" fn(usize) = std::mem::transmute(b + RVA_OBJ_HIDE);
        let clear_cached_fn: unsafe extern "win64" fn(usize) =
            std::mem::transmute(b + RVA_OBJ_CLEAR_CACHED);
        hide_fn(provider);
        clear_cached_fn(provider);
    }
}

/// Returns `true` when the active script thread has a valid `CGameScriptHandler*` (`0x00A5_4D90`),
/// required before calling `STREAMING::REQUEST_ANIM_DICT` / `HAS_ANIM_DICT_LOADED`.
pub unsafe fn has_current_script_handler_locked() -> bool {
    let b = base();
    if b == 0 {
        return false;
    }
    let f: unsafe extern "win64" fn() -> usize =
        unsafe { std::mem::transmute(b + RVA_GET_CURRENT_SCRIPT_HANDLER) };
    is_valid_ptr(unsafe { f() })
}

pub unsafe fn does_anim_dict_exist_locked(dict_hash: u32) -> bool {
    let b = base();
    if b == 0 || dict_hash == 0 {
        return false;
    }
    let f: unsafe extern "win64" fn(u32) -> u8 =
        unsafe { std::mem::transmute(b + RVA_DOES_ANIM_DICT_EXIST) };
    unsafe { f(dict_hash) != 0 }
}

pub unsafe fn request_anim_dict_locked(dict_hash: u32) {
    let b = base();
    if b == 0 || dict_hash == 0 || !unsafe { has_current_script_handler_locked() } {
        return;
    }
    let f: unsafe extern "win64" fn(u32) =
        unsafe { std::mem::transmute(b + RVA_REQUEST_ANIM_DICT) };
    unsafe { f(dict_hash) };
}

pub unsafe fn has_anim_dict_loaded_locked(dict_hash: u32) -> bool {
    let b = base();
    if b == 0 || dict_hash == 0 || !unsafe { has_current_script_handler_locked() } {
        return false;
    }
    let f: unsafe extern "win64" fn(u32) -> u8 =
        unsafe { std::mem::transmute(b + RVA_HAS_ANIM_DICT_LOADED) };
    unsafe { f(dict_hash) != 0 }
}

pub unsafe fn remove_anim_dict_locked(dict_hash: u32) {
    let b = base();
    if b == 0 || dict_hash == 0 {
        return;
    }
    let f: unsafe extern "win64" fn(u32) =
        unsafe { std::mem::transmute(b + RVA_REMOVE_ANIM_DICT) };
    unsafe { f(dict_hash) };
}

pub unsafe fn get_anim_clip_locked(dict_hash: u32, clip_hash: u32) -> usize {
    let b = base();
    if b == 0 || dict_hash == 0 || clip_hash == 0 {
        return 0;
    }
    let f: unsafe extern "win64" fn(u32, u32, u32) -> usize =
        unsafe { std::mem::transmute(b + RVA_GET_ANIM_CLIP) };
    unsafe { f(dict_hash, clip_hash, 1) }
}

#[repr(C, align(16))]
struct ScriptedAnimParams {
    raw: [u8; 0x90],
}

/// Dispatches GTA 6's native `TASK::TASK_SCRIPTED_ANIMATION` (`0x044F_2930`) on `ped`.
/// `flags1`: bit 0 (`1`) = looping. `flags2`: `0` = primary full-body task.
/// Must be called on the script thread under `RVA_NATIVES_LOCK` after `has_anim_dict_loaded_locked`.
pub unsafe fn task_scripted_anim_locked(
    ped: usize,
    dict_hash: u32,
    clip_hash: u32,
    duration_ms: i32,
    flags1: u64,
    flags2: u64,
    blend_in_sec: f32,
    blend_out_sec: f32,
) -> Option<usize> {
    let b = base();
    if b == 0 || !is_valid_ptr(ped) || dict_hash == 0 || clip_hash == 0 {
        return None;
    }
    let clip_ptr = unsafe { get_anim_clip_locked(dict_hash, clip_hash) };
    if !is_valid_ptr(clip_ptr) {
        return None;
    }
    let ent_ref = unsafe { entity_to_ref16_locked(ped)? };
    let mut params = ScriptedAnimParams { raw: [0u8; 0x90] };
    unsafe {
        let p = params.raw.as_mut_ptr();
        std::ptr::write_unaligned(p.add(0x08) as *mut u32, dict_hash);
        std::ptr::write_unaligned(p.add(0x0C) as *mut u32, clip_hash);
        std::ptr::write_unaligned(p.add(0x10) as *mut f32, 0.0f32);
        std::ptr::write_unaligned(p.add(0x14) as *mut f32, 1.0f32);
        std::ptr::write_unaligned(p.add(0x18) as *mut f32, 1.0f32);
        std::ptr::write_unaligned(p.add(0x1C) as *mut u32, 0u32);
        std::ptr::write_unaligned(p.add(0x20) as *mut f32, blend_in_sec);
        std::ptr::write_unaligned(p.add(0x24) as *mut f32, blend_out_sec);
        std::ptr::write_unaligned(p.add(0x28) as *mut i32, duration_ms);
        std::ptr::write_unaligned(p.add(0x38) as *mut u64, flags1);
        std::ptr::write_unaligned(p.add(0x40) as *mut u64, flags2);
        std::ptr::write_unaligned(p.add(0x50) as *mut f32, blend_out_sec);
    }
    let f: unsafe extern "win64" fn(*const EntityRef16, *const ScriptedAnimParams) =
        unsafe { std::mem::transmute(b + RVA_TASK_SCRIPTED_ANIM) };
    unsafe { f(&ent_ref, &params) };
    Some(clip_ptr)
}

#[repr(C, align(16))]
struct Align16Vec4([f32; 4]);

/// Tasks an NPC driver `ped` in `veh` to drive along roads to `dest` via GTA 6's Taxi/RydeMe
/// `TASK::TASK_VEHICLE_DRIVE_TO_COORD` (`0x05C3_A530` -> `0x05C3_A5D0`, wrapper `0x1444C9250`,
/// `tid = 0xCD`). Returns `true` ONLY when `GiveVehicleDriveTask` (`0x141B7E490`) actually
/// allocates and attaches a non-null `CTask*` to `ped`/`veh`. Script thread under `RVA_NATIVES_LOCK`.
pub unsafe fn task_vehicle_drive_to_coord_taxi_locked(
    ped: usize,
    veh: usize,
    dest: Vec3,
    speed_mps: f32,
    driving_mode: i32,
    drive_mode_type: i32,
    slow_range_m: f32,
    stop_range_m: f32,
) -> bool {
    let b = base();
    if b == 0
        || !is_valid_ptr(ped)
        || !is_valid_ptr(veh)
        || !dest.x.is_finite()
        || !dest.y.is_finite()
        || !dest.z.is_finite()
    {
        return false;
    }
    let Some(ped_ref) = (unsafe { entity_to_ref16_locked(ped) }) else { return false };
    let Some(veh_ref) = (unsafe { entity_ptr_to_ref16_locked(veh) }) else { return false };
    let coord = Align16Vec4([dest.x, dest.y, dest.z, 0.0]);
    let stop_r = stop_range_m.max(1.5);
    let slow_r = slow_range_m.max(stop_r + 2.0);
    let f: unsafe extern "win64" fn(
        *const EntityRef16,
        *const EntityRef16,
        *const Align16Vec4,
        f32,
        i32,
        i32,
        f32,
        f32,
        u8,
        u8,
    ) -> usize = unsafe { std::mem::transmute(b + RVA_TASK_VEH_DRIVE_TO_COORD_TAXI) };
    let task_ptr = unsafe {
        f(
            &ped_ref,
            &veh_ref,
            &coord,
            speed_mps.clamp(4.0, 35.0),
            driving_mode,
            drive_mode_type.clamp(0, 9),
            slow_r,
            stop_r,
            0,
            0,
        )
    };
    task_ptr != 0
}

/// Tasks an NPC driver `ped` in `veh` to drive smoothly along roads to `dest` via
/// `TASK::TASK_VEHICLE_DRIVE_TO_COORD_LONGRANGE` (`0x044D_A330`). Script thread under `RVA_NATIVES_LOCK`.
pub unsafe fn task_vehicle_drive_to_coord_locked(
    ped: usize,
    veh: usize,
    dest: Vec3,
    speed_mps: f32,
    stop_range_m: f32,
    driving_mode: i32,
) -> bool {
    let b = base();
    if b == 0
        || !is_valid_ptr(ped)
        || !is_valid_ptr(veh)
        || !dest.x.is_finite()
        || !dest.y.is_finite()
        || !dest.z.is_finite()
    {
        return false;
    }
    let Some(ped_ref) = (unsafe { entity_to_ref16_locked(ped) }) else { return false };
    let Some(veh_ref) = (unsafe { entity_ptr_to_ref16_locked(veh) }) else { return false };
    let coord = Align16Vec4([dest.x, dest.y, dest.z, 0.0]);
    let f: unsafe extern "win64" fn(
        *const EntityRef16,
        *const EntityRef16,
        *const Align16Vec4,
        f32,
        f32,
        i32,
        u8,
    ) = unsafe { std::mem::transmute(b + RVA_TASK_VEH_DRIVE_TO_COORD) };
    unsafe {
        f(
            &ped_ref,
            &veh_ref,
            &coord,
            speed_mps.clamp(2.0, 35.0),
            stop_range_m.max(1.5),
            driving_mode,
            0,
        );
    }
    true
}

/// Tasks an NPC driver `ped` in `veh` to park cleanly at `dest` facing `heading_rad` via
/// `TASK::TASK_VEHICLE_PARK` (`0x044D_8670`). Script thread under `RVA_NATIVES_LOCK`.
pub unsafe fn task_vehicle_park_locked(
    ped: usize,
    veh: usize,
    dest: Vec3,
    heading_rad: f32,
    mode: i32,
    radius_deg: f32,
    keep_engine_on: bool,
) -> bool {
    let b = base();
    if b == 0
        || !is_valid_ptr(ped)
        || !is_valid_ptr(veh)
        || !dest.x.is_finite()
        || !dest.y.is_finite()
        || !dest.z.is_finite()
    {
        return false;
    }
    let Some(ped_ref) = (unsafe { entity_to_ref16_locked(ped) }) else { return false };
    let Some(veh_ref) = (unsafe { entity_ptr_to_ref16_locked(veh) }) else { return false };
    let coord = Align16Vec4([dest.x, dest.y, dest.z, 0.0]);
    let f: unsafe extern "win64" fn(
        *const EntityRef16,
        *const EntityRef16,
        *const Align16Vec4,
        f32,
        i32,
        f32,
        u8,
    ) = unsafe { std::mem::transmute(b + RVA_TASK_VEH_PARK) };
    unsafe {
        f(
            &ped_ref,
            &veh_ref,
            &coord,
            heading_rad,
            mode,
            radius_deg.clamp(10.0, 180.0),
            u8::from(keep_engine_on),
        );
    }
    true
}

/// Tasks an NPC driver `ped` in `veh` to cruise away naturally along roads via
/// `TASK::TASK_VEHICLE_DRIVE_WANDER` (`0x01B7_E0E0`). Script thread under `RVA_NATIVES_LOCK`.
pub unsafe fn task_vehicle_drive_wander_locked(
    ped: usize,
    veh: usize,
    speed_mps: f32,
    driving_mode: i32,
) -> bool {
    let b = base();
    if b == 0 || !is_valid_ptr(ped) || !is_valid_ptr(veh) {
        return false;
    }
    let Some(ped_ref) = (unsafe { entity_to_ref16_locked(ped) }) else { return false };
    let Some(veh_ref) = (unsafe { entity_ptr_to_ref16_locked(veh) }) else { return false };
    let f: unsafe extern "win64" fn(*const EntityRef16, *const EntityRef16, f32, i32, u8) =
        unsafe { std::mem::transmute(b + RVA_TASK_VEH_WANDER) };
    unsafe {
        f(&ped_ref, &veh_ref, speed_mps.clamp(4.0, 28.0), driving_mode, 0);
    }
    true
}

/// Reads GTA 6's native `(species_hash, model_info_gender_flags, req_info_gender_flags)` for `ped`.
/// Verified directly against `0x1433AB070`, `0x1427BCD34`, `0x144EAD9E0`, and `0x141D25A40`.
pub fn ped_gender_debug(ped: usize) -> Option<(u32, u8, Option<u8>)> {
    let b = base();
    if b == 0 || !is_ped_live(ped) {
        return None;
    }
    let mi = unsafe { rd::<usize>(ped + ENT_MODEL_INFO_OFF)? };
    if !is_valid_ptr(mi) {
        return None;
    }
    let species = unsafe { rd::<u32>(mi + MI_SPECIES_OFF)? };
    let mi_flags = unsafe { rd::<u8>(mi + MI_GENDER_FLAGS_OFF)? };
    let req_flags = unsafe { rd::<u32>(ped + ENT_HANDLE_OFF) }.and_then(|handle| {
        let get_req: unsafe extern "win64" fn(u32) -> usize =
            unsafe { std::mem::transmute(b + RVA_GET_REQ_INFO) };
        let req = unsafe { get_req(handle) };
        if is_valid_ptr(req) {
            unsafe { rd::<u8>(req + REQ_INFO_GENDER_FLAGS_OFF) }
        } else {
            None
        }
    });
    Some((species, mi_flags, req_flags))
}

/// Returns `true` iff `ped` is a live adult human male according to GTA 6's native engine checks:
/// - Human species (`0x144EAD9E0` / `0x1433AB07D`): `species == 0 || species == 0xF6A7_0676` (`species_human`).
/// - Male gender: per-instance `byte [GetReqInfo(handle) + 0x2B] & 0x08 != 0` (`0x141D25A60`),
///   falling back to archetype `byte [CPedModelInfo + 0x294] & 0x04 != 0` (`0x1433AB08E`, `0x1427BCD48`)
///   when a distant/LOD ped does not have its req_info component attached yet.
/// Works reliably at any distance (even for seated traffic drivers with LOD skeletons).
pub fn is_ped_male_human(ped: usize) -> bool {
    let Some((species, mi_flags, req_flags)) = ped_gender_debug(ped) else {
        return false;
    };
    if species != 0 && species != PED_SPECIES_HUMAN {
        return false;
    }
    if let Some(rf) = req_flags {
        (rf & 0x08) != 0
    } else {
        (mi_flags & 0x04) != 0
    }
}

/// 100% native, TLS-free lookup of the live `CPed*` seated in `veh`'s `seat` (`-1` = driver,
/// `0` = front passenger, `1+` = rear seats), directly calling GTA 6's `GetSeatManager`
/// (`0x144EB3780`) + `CSeatManager::GetPedInSeat` (`0x144DB6390`) verified inside
/// `VEHICLE::GET_PED_IN_VEHICLE_SEAT` (`0x144AAE900`).
pub fn get_ped_in_vehicle_seat(veh: usize, seat: i32) -> Option<usize> {
    let b = base();
    let seat_idx = seat.checked_add(1)?;
    if b == 0 || !is_vehicle_live(veh) || !(0..=15).contains(&seat_idx) {
        return None;
    }
    let handle = unsafe { rd::<u32>(veh + ENT_HANDLE_OFF)? };
    let get_mgr: unsafe extern "win64" fn(u32) -> usize =
        unsafe { std::mem::transmute(b + RVA_GET_SEAT_MANAGER) };
    let seat_mgr = unsafe { get_mgr(handle) };
    if !is_valid_ptr(seat_mgr) {
        return None;
    }
    let get_ped: unsafe extern "win64" fn(usize, u32) -> usize =
        unsafe { std::mem::transmute(b + RVA_GET_PED_IN_SEAT) };
    let ped = unsafe { get_ped(seat_mgr + 0x40, seat_idx as u32) };
    (is_valid_ptr(ped) && is_ped_live(ped)).then_some(ped)
}

/// Returns `(front_driver, front_passenger)` for `veh` using GTA 6's native `CSeatManager` seat
/// slots (`seat = -1` driver, `seat = 0` front passenger).
pub fn find_vehicle_front_occupants(veh: usize) -> (Option<usize>, Option<usize>) {
    (
        get_ped_in_vehicle_seat(veh, -1),
        get_ped_in_vehicle_seat(veh, 0),
    )
}

/// Immediately seats `ped` into `veh`'s `seat` (`-1` = driver, `0` = front passenger) via verified
/// native `PED::SET_PED_INTO_VEHICLE` (`0x04C0_3010`, wrapper `0x144BF8EA0`). Must run on script
/// thread under `RVA_NATIVES_LOCK`.
pub unsafe fn set_ped_into_vehicle_locked(ped: usize, veh: usize, seat: i32) -> bool {
    let b = base();
    if b == 0 || !is_ped_live(ped) || !is_vehicle_live(veh) {
        return false;
    }
    let Some(veh_ref) = (unsafe { entity_ptr_to_ref16_locked(veh) }) else {
        return false;
    };
    let f: unsafe extern "win64" fn(usize, *const EntityRef16, i32) =
        unsafe { std::mem::transmute(b + RVA_SET_PED_INTO_VEHICLE) };
    unsafe { f(ped, &veh_ref, seat) };
    true
}

/// Unlocks `veh`'s doors (`CARLOCK_UNLOCKED = 1`) via verified `GetVehComp` (`0x04EB_3780`) +
/// `SetVehicleDoorLockState(vc, 1, 1, 0)` (`0x00FC_5030`).
pub unsafe fn unlock_vehicle_doors_locked(veh: usize) -> bool {
    let b = base();
    if b == 0 || !is_vehicle_live(veh) {
        return false;
    }
    let Some(handle) = (unsafe { rd::<u32>(veh + ENT_HANDLE_OFF) }) else {
        return false;
    };
    let get_vc: unsafe extern "win64" fn(u32) -> usize =
        unsafe { std::mem::transmute(b + RVA_GET_SEAT_MANAGER) };
    let vc = unsafe { get_vc(handle) };
    if !is_valid_ptr(vc) {
        return false;
    }
    let set_lock: unsafe extern "C" fn(usize, u32, u8, u8) =
        unsafe { std::mem::transmute(b + RVA_SET_VEHICLE_LOCK_STATE) };
    unsafe { set_lock(vc, 1, 1, 0) };
    true
}

/// Reads `veh`'s current `CVehicleLockComponent` lock state (`[vc + 0xF4C]`, e.g. `1` = unlocked,
/// `2` = locked, `7` = break-in, `11` (`0xB`) = per-door locks).
pub fn vehicle_door_lock_state(veh: usize) -> Option<u32> {
    let b = base();
    if b == 0 || !is_vehicle_live(veh) {
        return None;
    }
    let handle = unsafe { rd::<u32>(veh + ENT_HANDLE_OFF)? };
    let get_vc: unsafe extern "win64" fn(u32) -> usize =
        unsafe { std::mem::transmute(b + RVA_GET_SEAT_MANAGER) };
    let vc = unsafe { get_vc(handle) };
    if !is_valid_ptr(vc) {
        return None;
    }
    unsafe { rd::<u32>(vc + 0xF4C) }
}

/// Queries GTA 6's real `TASK::GET_SCRIPT_TASK_STATUS` (`0x044F_5070`, wrapper `0x1444BF470`) for
/// `script_task_id` (`0x05` turn-to-face, `0x30` enter-vehicle, `0xCD` vehicle-drive-to-coord).
/// Returns `0` (Waiting) or `1` (Performing) while active, `7` when finished/not running.
/// Must run on the script thread under `RVA_NATIVES_LOCK`.
pub unsafe fn get_script_task_status_locked(ped: usize, script_task_id: u32) -> i32 {
    let b = base();
    if b == 0 || !is_ped_live(ped) {
        return 7;
    }
    let Some(ped_ref) = (unsafe { entity_to_ref16_locked(ped) }) else {
        return 7;
    };
    let f: unsafe extern "win64" fn(*const EntityRef16, u32) -> i32 =
        unsafe { std::mem::transmute(b + RVA_GET_SCRIPT_TASK_STATUS) };
    unsafe { f(&ped_ref, script_task_id) }
}

/// Returns `true` iff `GET_SCRIPT_TASK_STATUS(ped, script_task_id)` reports `0` (Waiting) or
/// `1` (Performing). Must run on the script thread under `RVA_NATIVES_LOCK`.
pub unsafe fn is_script_task_active_locked(ped: usize, script_task_id: u32) -> bool {
    matches!(unsafe { get_script_task_status_locked(ped, script_task_id) }, 0 | 1)
}

/// Tasks `ped` to stand in place and turn smoothly to face `target_ent` for `duration_ms` via
/// GTA 6's verified `TASK::TASK_TURN_PED_TO_FACE_ENTITY` (`0x044E_C280`, wrapper `0x1444C4340`,
/// `tid = 0x05`). Must run on the script thread under `RVA_NATIVES_LOCK`.
pub unsafe fn task_turn_ped_to_face_entity_locked(
    ped: usize,
    target_ent: usize,
    duration_ms: i32,
) -> bool {
    let b = base();
    if b == 0 || !is_ped_live(ped) || !is_valid_ptr(target_ent) {
        return false;
    }
    let Some(ped_ref) = (unsafe { entity_to_ref16_locked(ped) }) else {
        return false;
    };
    let safe_ms = duration_ms.clamp(500, 120_000);
    let f: unsafe extern "win64" fn(*const EntityRef16, usize, i32) =
        unsafe { std::mem::transmute(b + RVA_TASK_TURN_PED_TO_FACE_ENTITY) };
    unsafe { f(&ped_ref, target_ent, safe_ms) };
    true
}
