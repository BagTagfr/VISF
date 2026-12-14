//! Native GTA 6 3D ped vocalization / sexual moan & breathing scheduler.
//!
//! Uses GTA 6's real `audSpeechAudioEntity` playback pipeline verified in `game_scarlett_master.exe` (1.0.2.1):
//! - `audSpeechInitParams::ctor` (`0x1407D1E30`, max touched offset `+0x1CC`, 16-byte aligned)
//! - `audSpeechInitParams::SetSpeechParams` (`0x142A9E610`, `SPEECH_PARAMS_FORCE = 0xF85DD899`)
//! - `PlayPedSpeech(CPed*, &params, &out_handle) -> i32` (`0x141799F00` -> `0x140A60AF0` -> `0x140E80F90`)
//!   - Return codes `0x4B..=0x4F` (`75..=79`) confirm native playback started (`0x144C0D557`).
//! - `SpeechHandle::Resolve` (`0x1451DC190`), `StopSpeechHandle` (`0x140D87A10`), `SpeechHandle::dtor` (`0x14068ADE0`)
//! - `audSpeechInitParams::dtor` (`0x1403C9020` + `0x144D9C130` heap buffer free when `word [params + 0xE2] != 0`)
//!
//! Native audio banks verified in `audio.rpf/sfx/core.speech.vofx.rpf/`:
//! - `lucia_01..04.awc` (voice `LUCIA = 0x2FE5AF54`, verified at `0x142A9786E`):
//!   `moan_intimate` (`0x07FBCDF1`, 8 takes), `kiss` (`0x7C110FCA`, 8 takes), `laugh_intimate` (`0x3EC00302`, 12 takes).
//! - `jason_01..04.awc` (voice `JASON = 0x257E5BAC`, verified at `0x142A97854`):
//!   `moan_intimate` (`0x07FBCDF1`, 8 takes), `kiss` (`0x7C110FCA`, 12 takes), `sigh_low` (`0x0DD631DF`), `sigh_high` (`0xB588D0FC`).
//!
//! Timer isolation during Phase B (Pipework scene paused):
//! `mandy_sink::hook_compute_speech_timer_id` (`0x142A9B750`) checks `is_intimacy_speech_context(*(u32*)(params + 0x130))`
//! and returns `Timer[0]` (unpaused) ONLY for these intimacy vocalizations while keeping Pipework mission dialogue
//! frozen on `Timer[6]`.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use crate::pack::OralRole;
use crate::rva::{
    RVA_PLAY_PED_SPEECH, RVA_SPEECH_GET_BANK_ID, RVA_SPEECH_GET_WAVE_SLOT, RVA_SPEECH_HANDLE_CTOR,
    RVA_SPEECH_HANDLE_DTOR, RVA_SPEECH_HANDLE_RESOLVE, RVA_SPEECH_INIT_PARAMS_CTOR, RVA_SPEECH_INIT_PARAMS_DTOR,
    RVA_SPEECH_LOAD_BANK, RVA_SPEECH_RELEASE_BANK, RVA_SPEECH_REQUEST_BANK, RVA_SPEECH_SET_PARAMS,
    RVA_SPEECH_SOUND_VTABLE_DUMMY, RVA_SPEECH_SOUND_VTABLE_WAVE, RVA_STOP_SPEECH_HANDLE, RVA_SYS_MEM_FREE, base,
    is_ped_live, is_valid_ptr, rd, speech_api_verified,
};

/// Un-finalized RAGE `atPartialStringHash` (lowercase ASCII, namespace `0x12` at `0x142AAAA18`).
/// `[audSpeechInitParams + 0x130]` MUST store the partial hash because `0x1451A75E0`, `0x141FC0750`,
/// and `0x1412B7BD0` apply the JOAAT finalizer themselves and binary-search `.dat` context tables by
/// the partial hash (`0x1451A79E1`).
#[inline]
pub const fn partial_joaat(s: &str) -> u32 {
    let bytes = s.as_bytes();
    let mut h: u32 = 0;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        let c = if b >= b'A' && b <= b'Z' { b + 32 } else if b == b'\\' { b'/' } else { b };
        h = h.wrapping_add(c as u32);
        h = h.wrapping_add(h << 10);
        h ^= h >> 6;
        i += 1;
    }
    h
}

/// Verified native GTA 6 speech/VOFX partial context hashes (`atPartialStringHash(lower)`).
pub const CTX_MOAN_INTIMATE: u32 = partial_joaat("moan_intimate"); // 0x273A_9A3C (final 0x07FB_CDF1)
pub const CTX_KISS: u32 = partial_joaat("kiss"); // 0xB792_0F83 (final 0x7C11_0FCA)
pub const CTX_LAUGH_INTIMATE: u32 = partial_joaat("laugh_intimate"); // 0xBFAF_2EE6 (final 0x3EC0_0302)
pub const CTX_SIGH_LOW: u32 = partial_joaat("sigh_low"); // 0xA253_938A (final 0x0DD6_31DF)
pub const CTX_SIGH_HIGH: u32 = partial_joaat("sigh_high"); // 0xCFAB_0C82 (final 0xB588_D0FC)

/// Verified VOFX voice-bank hashes (`audio.rpf` `DAT18` SPC table `blob[14]`):
/// Regular dialogue voices (`lucia = 0x2FE5_AF54`, `jason = 0x257E_5BAC`) do NOT contain VOFX;
/// `moan_intimate`, `kiss`, `laugh_intimate`, `sigh_low`, and `sigh_high` live in the 4 VOFX voice
/// banks per character (`lucia_01..04`, `jason_01..04`, 2 takes per bank = 8 takes each).
pub const VOICE_LUCIA_VOFX: [u32; 4] = [
    0xACC5_032E, // joaat("lucia_01")
    0x2CB1_8305, // joaat("lucia_02")
    0xA2F0_6F81, // joaat("lucia_03")
    0x9094_CACA, // joaat("lucia_04")
];
pub const VOICE_JASON_VOFX: [u32; 4] = [
    0x6A3D_6867, // joaat("jason_01")
    0x3B9F_8B2C, // joaat("jason_02")
    0x1582_BEF3, // joaat("jason_03")
    0xE7E0_63B3, // joaat("jason_04")
];

/// Verified `SpeechParams` preset hash (`0x1403DA5D6`, `0x14413940F`).
const SPEECH_PARAMS_FORCE: u32 = 0xF85D_D899;

/// Verified `audSpeechInitParams` field offsets (`0x142AAA9E0`, `0x1407D1E30`, `0x140E80FC8`, `0x142A9ACBB`).
const OFF_PARAMS_PINNED_SLOT: usize = 0x48; // `0x1407D1E75` sets `0x1FFFF`; copied to `[live + 0x1EC]` -> `PrepCheck2` (`0x142A94480`)
const OFF_PARAMS_COLLISION_MASK: usize = 0x80; // `0x1407D2078` sets `0xFF`; `0` avoids `rc=0x1f` (`0x142A90741`) on paused Pipework lines
const OFF_PARAMS_BUF_PTR: usize = 0xD8;
const OFF_PARAMS_BUF_FLAG: usize = 0xE2;
const OFF_PARAMS_VOICE_HASH: usize = 0x118;
const OFF_PARAMS_SUB_DTOR: usize = 0x120;
const OFF_PARAMS_CONTEXT_HASH: usize = 0x130;
const OFF_PARAMS_SCRIPT_FLAG: usize = 0x19B;
const OFF_PARAMS_ALLOW_REPEAT_A: usize = 0x1A2;
const OFF_PARAMS_ALLOW_REPEAT_B: usize = 0x1A8;
const OFF_PARAMS_SKIP_PROB_ROLL: usize = 0x1B4; // `0x142A9ACBB`: skips random probability roll (`rc=0x3b`)

const INVALID_SLOT_HANDLE: u32 = 0x1FFFF;

/// Stable-address wave slot request registered with `RVA_SPEECH_REQUEST_BANK` (`0x14582DFC0`) and
/// streamed into RAM via `RVA_SPEECH_LOAD_BANK` (`0x14585F530`, reads `[+0x08]` slot_handle & `[+0x10]` bank_id).
/// `0x141417716` stores the raw pointer to this struct in the wave slot's listener array, so instances
/// MUST live in `PINNED_BANK_REFS` at fixed static addresses and only be accessed on the main thread.
#[repr(C, align(16))]
#[derive(Clone, Copy)]
struct BankSlotRef {
    pad0: u64,        // +0x00
    slot_handle: u32, // +0x08 (filled by RVA_SPEECH_REQUEST_BANK)
    pad1: u32,        // +0x0C
    bank_id: u32,     // +0x10 (read by RVA_SPEECH_LOAD_BANK = 0x14585F530)
    pad2: u32,        // +0x14
    pad3: u64,        // +0x18
}

impl BankSlotRef {
    const fn empty() -> Self {
        Self { pad0: 0, slot_handle: INVALID_SLOT_HANDLE, pad1: 0, bank_id: u32::MAX, pad2: 0, pad3: 0 }
    }
}

/// Verified `atArray<u32>` flags wrapper passed as `r8` to `0x14582DFC0` (`0x142A94839`, `0x141E003B6`).
#[repr(C)]
struct BankFlagsArray {
    ptr: *const u32,
    count_cap: u32, // `0x0002_0001` (count=1, cap=2)
    pad: u32,
}

/// `bit 0 = SPEECH_VOCALIZATIONS_BANK_SPECIFIC` (`0x14582E0CA`), `bit 1 = SPEECH_VOCALIZATIONS_BANK_GENERIC` (`0x14582E2A9`).
static PIN_BANK_FLAGS_VALUE: u32 = 3;

/// The 4 pinned VOFX banks kept resident in `SPEECH_VOCALIZATIONS_BANK_SPECIFIC` / `GENERIC` for the scene:
/// `[0..2]` = Lucia (`lucia_01`, `lucia_02`), `[2..4]` = Jason (`jason_01`, `jason_02`).
const PINNED_BANK_VOICES: [u32; 4] = [
    VOICE_LUCIA_VOFX[0],
    VOICE_LUCIA_VOFX[1],
    VOICE_JASON_VOFX[0],
    VOICE_JASON_VOFX[1],
];
const PINNED_BANK_NAMES: [&str; 4] = ["lucia_01", "lucia_02", "jason_01", "jason_02"];

/// Main-thread-only fixed-address bank slot refs (never moved while registered with the wave slot!).
static mut PINNED_BANK_REFS: [BankSlotRef; 4] = [
    BankSlotRef::empty(),
    BankSlotRef::empty(),
    BankSlotRef::empty(),
    BankSlotRef::empty(),
];

/// `PlayPedSpeech` (`0x141799F00` -> `0x140E80F90`) success return range (`0x144C0D557`).
#[inline]
pub const fn is_play_speech_ok(rc: i32) -> bool {
    rc >= 0x4B && rc <= 0x4F
}

/// Returns `true` if `ctx_hash` is one of our intimacy vocalization contexts, used by
/// `mandy_sink::hook_compute_speech_timer_id` to route intimacy moans onto unpaused `Timer[0]`
/// while keeping Pipework mission dialogue paused on `Timer[6]`.
#[inline]
pub const fn is_intimacy_speech_context(ctx_hash: u32) -> bool {
    matches!(ctx_hash, CTX_MOAN_INTIMATE | CTX_KISS | CTX_LAUGH_INTIMATE | CTX_SIGH_LOW | CTX_SIGH_HIGH)
}

#[inline]
pub const fn context_name(ctx_hash: u32) -> &'static str {
    match ctx_hash {
        CTX_MOAN_INTIMATE => "moan_intimate",
        CTX_KISS => "kiss",
        CTX_LAUGH_INTIMATE => "laugh_intimate",
        CTX_SIGH_LOW => "sigh_low",
        CTX_SIGH_HIGH => "sigh_high",
        _ => "unknown",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VocalMood {
    ForeplayKiss,
    Oral,
    SlowSex,
    FastSex,
}

impl VocalMood {
    pub fn classify(stage_id: &str, stage_label: &str, oral_mouth_open: f32) -> Self {
        if oral_mouth_open > 0.3 {
            return Self::Oral;
        }
        let s = format!("{} {}", stage_id.to_ascii_lowercase(), stage_label.to_ascii_lowercase());
        if s.contains("oral") || s.contains("blowjob") {
            Self::Oral
        } else if s.contains("kiss") || s.contains("foreplay") {
            Self::ForeplayKiss
        } else if s.contains("fast") || s.contains("press") || s.contains("cowgirl") {
            Self::FastSex
        } else {
            Self::SlowSex
        }
    }
}

/// Verified size: `0x140E815B2` reads `ymm1` from `[params + 0x1E9..+0x209]` and `0x142A9CBA0`
/// writes `[params + 0x1F0]`, so we allocate `0x240` bytes (16-byte aligned, zeroed).
#[repr(C, align(16))]
struct SpeechInitParams([u8; 0x240]);

#[repr(C, align(16))]
#[derive(Clone, Copy, Default)]
struct SpeechHandle([u64; 2]);

struct AudioState {
    active: bool,
    pending_stop: bool,
    banks_pinned: bool,
    banks_ready_logged: bool,
    banks_pin_ms: u64,
    pinned_ok: [bool; 4],
    bank_status: [i32; 4],
    actor0: usize,
    actor1: usize,
    mood: VocalMood,
    oral_role: OralRole,
    speed: f32,
    next_actor0_ms: u64,
    next_actor1_ms: u64,
    handle0: SpeechHandle,
    handle1: SpeechHandle,
    probe0_at_ms: u64,
    probe1_at_ms: u64,
    probed0: u32,
    probed1: u32,
    rng: u64,
    played_ok: u64,
    played_fail: u64,
    logged_ok0: u32,
    logged_ok1: u32,
    last_fail_log_ms: u64,
}

impl AudioState {
    const fn new() -> Self {
        Self {
            active: false,
            pending_stop: false,
            banks_pinned: false,
            banks_ready_logged: false,
            banks_pin_ms: 0,
            pinned_ok: [false; 4],
            bank_status: [-1; 4],
            actor0: 0,
            actor1: 0,
            mood: VocalMood::ForeplayKiss,
            oral_role: OralRole::None,
            speed: 1.0,
            next_actor0_ms: 0,
            next_actor1_ms: 0,
            handle0: SpeechHandle([0, 0]),
            handle1: SpeechHandle([0, 0]),
            probe0_at_ms: 0,
            probe1_at_ms: 0,
            probed0: 0,
            probed1: 0,
            rng: 0x9E37_79B9_7F4A_7C15,
            played_ok: 0,
            played_fail: 0,
            logged_ok0: 0,
            logged_ok1: 0,
            last_fail_log_ms: 0,
        }
    }

    #[inline]
    fn next_u32(&mut self) -> u32 {
        self.rng = self.rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.rng >> 32) as u32
    }

    #[inline]
    fn rand_range_ms(&mut self, lo: u64, hi: u64) -> u64 {
        if hi <= lo {
            return lo;
        }
        lo + (u64::from(self.next_u32()) % (hi - lo + 1))
    }

    fn pick_context_and_delay(&mut self, is_female: bool) -> (u32, u64) {
        let roll = self.next_u32() % 100;
        let inv_spd = (1.0 / self.speed.clamp(0.4, 2.5)) as f64;
        let scale = |ms: u64| ((ms as f64) * inv_spd).clamp(650.0, 6500.0) as u64;
        match (self.mood, is_female) {
            (VocalMood::ForeplayKiss, true) => {
                let ctx = if roll < 68 {
                    CTX_MOAN_INTIMATE
                } else if roll < 90 {
                    CTX_KISS
                } else {
                    CTX_LAUGH_INTIMATE
                };
                let d = self.rand_range_ms(950, 1650);
                (ctx, scale(d))
            }
            (VocalMood::ForeplayKiss, false) => {
                let ctx = if roll < 42 {
                    CTX_MOAN_INTIMATE
                } else if roll < 76 {
                    CTX_KISS
                } else {
                    CTX_SIGH_LOW
                };
                let d = self.rand_range_ms(1900, 3000);
                (ctx, scale(d))
            }
            (VocalMood::Oral, true) => {
                if self.oral_role == OralRole::MaleToFemale {
                    // Female (Lucia) receiving cunnilingus / facesitting: unobstructed lead moans!
                    let ctx = if roll < 92 { CTX_MOAN_INTIMATE } else { CTX_LAUGH_INTIMATE };
                    let d = self.rand_range_ms(850, 1450);
                    (ctx, scale(d))
                } else {
                    // Consistent breathy female reactions while kneeling (not a 3.5s silence gap)
                    let ctx = if roll < 88 { CTX_MOAN_INTIMATE } else { CTX_KISS };
                    let d = self.rand_range_ms(1450, 2350);
                    (ctx, scale(d))
                }
            }
            (VocalMood::Oral, false) => {
                if self.oral_role == OralRole::MaleToFemale {
                    // Male giving cunnilingus / facesitting: softer, less frequent low breaths/kisses.
                    let ctx = if roll < 55 { CTX_KISS } else { CTX_SIGH_LOW };
                    let d = self.rand_range_ms(2200, 3400);
                    (ctx, scale(d))
                } else {
                    // Male lead reactions while receiving oral
                    let ctx = if roll < 65 {
                        CTX_MOAN_INTIMATE
                    } else if roll < 85 {
                        CTX_SIGH_LOW
                    } else {
                        CTX_SIGH_HIGH
                    };
                    let d = self.rand_range_ms(1350, 2250);
                    (ctx, scale(d))
                }
            }
            (VocalMood::SlowSex, true) => {
                let ctx = if roll < 90 {
                    CTX_MOAN_INTIMATE
                } else if roll < 96 {
                    CTX_LAUGH_INTIMATE
                } else {
                    CTX_KISS
                };
                let d = self.rand_range_ms(950, 1650);
                (ctx, scale(d))
            }
            (VocalMood::SlowSex, false) => {
                let ctx = if roll < 65 {
                    CTX_MOAN_INTIMATE
                } else if roll < 86 {
                    CTX_SIGH_LOW
                } else {
                    CTX_SIGH_HIGH
                };
                let d = self.rand_range_ms(2000, 3100);
                (ctx, scale(d))
            }
            (VocalMood::FastSex, true) => {
                let ctx = CTX_MOAN_INTIMATE;
                let d = self.rand_range_ms(750, 1200);
                (ctx, scale(d))
            }
            (VocalMood::FastSex, false) => {
                let ctx = if roll < 75 { CTX_MOAN_INTIMATE } else { CTX_SIGH_HIGH };
                let d = self.rand_range_ms(1500, 2400);
                (ctx, scale(d))
            }
        }
    }

    fn pick_pinned_voice(&mut self, is_female: bool) -> (u32, usize) {
        let base_idx = if is_female { 0 } else { 2 };
        let loaded0 = self.bank_status[base_idx] == 3;
        let loaded1 = self.bank_status[base_idx + 1] == 3;
        let pick = match (loaded0, loaded1) {
            (true, true) => (self.next_u32() as usize) & 1,
            (true, false) => 0,
            (false, true) => 1,
            (false, false) => match (self.pinned_ok[base_idx], self.pinned_ok[base_idx + 1]) {
                (true, true) => (self.next_u32() as usize) & 1,
                (true, false) => 0,
                (false, true) => 1,
                (false, false) => (self.next_u32() as usize) & 1,
            },
        };
        let idx = base_idx + pick;
        (PINNED_BANK_VOICES[idx], idx)
    }
}

pub static ORIG_STOP_LIVE_SPEECH: AtomicUsize = AtomicUsize::new(0);
static STOP_OBSERVER_LOGGED: AtomicU32 = AtomicU32::new(0);

static STATE: Mutex<AudioState> = Mutex::new(AudioState::new());
static AUDIO_ENABLED: AtomicBool = AtomicBool::new(true);
/// Lock-free vocalization pulse timestamps & contexts for `face.rs` real-time lip/eye/brow sync.
static LAST_VOCAL_MS: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];
static LAST_VOCAL_CTX: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];

#[allow(dead_code)]
pub fn set_enabled(on: bool) {
    AUDIO_ENABLED.store(on, Ordering::Relaxed);
}

/// Returns `(envelope 0.0..=1.0, partial_ctx_hash)` for an actor's active vocalization pulse
/// so `face.rs` can modulate mouth parting, eye flutter, and brow lift in sync with live moans.
#[inline]
pub fn vocal_pulse(actor_idx: usize, now_ms: u64) -> (f32, u32) {
    if actor_idx > 1 {
        return (0.0, 0);
    }
    let t0 = LAST_VOCAL_MS[actor_idx].load(Ordering::Relaxed);
    if t0 == 0 || now_ms < t0 {
        return (0.0, 0);
    }
    let dt = now_ms.saturating_sub(t0);
    if dt >= 1050 {
        return (0.0, 0);
    }
    let ctx = LAST_VOCAL_CTX[actor_idx].load(Ordering::Relaxed);
    let env = if dt < 160 {
        // Smooth rise into the vocalization peak
        let u = dt as f32 / 160.0;
        u * u * (3.0 - 2.0 * u)
    } else {
        // Natural breathy release
        let u = ((dt - 160) as f32 / 890.0).clamp(0.0, 1.0);
        let s = 1.0 - u;
        s * s
    };
    (env, ctx)
}

/// Arms native vocalizations when an intimacy scene starts.
pub fn start_scene_audio(
    actor0: usize,
    actor1: usize,
    stage_id: &str,
    stage_label: &str,
    oral_mouth_open: f32,
    oral_role: OralRole,
    speed: f32,
    now_ms: u64,
) {
    let mood = VocalMood::classify(stage_id, stage_label, oral_mouth_open);
    if let Ok(mut s) = STATE.lock() {
        s.active = true;
        s.pending_stop = false;
        s.actor0 = actor0;
        s.actor1 = actor1;
        s.mood = mood;
        s.oral_role = oral_role;
        s.speed = speed.clamp(0.4, 2.5);
        s.rng ^= now_ms.wrapping_mul(0x517C_C1B7_2722_0A95);
        // Fire female vocalization as soon as the pinned VOFX banks finish loading (~60-80ms),
        // with Jason answering cleanly ~0.85s later.
        s.next_actor1_ms = now_ms.saturating_add(120);
        s.next_actor0_ms = now_ms.saturating_add(950);
        s.played_ok = 0;
        s.played_fail = 0;
        s.logged_ok0 = 0;
        s.logged_ok1 = 0;
        s.probe0_at_ms = 0;
        s.probe1_at_ms = 0;
        s.probed0 = 0;
        s.probed1 = 0;
        s.banks_ready_logged = false;
        s.banks_pin_ms = now_ms;
        s.last_fail_log_ms = 0;
    }
    LAST_VOCAL_MS[0].store(0, Ordering::Relaxed);
    LAST_VOCAL_MS[1].store(0, Ordering::Relaxed);
    LAST_VOCAL_CTX[0].store(0, Ordering::Relaxed);
    LAST_VOCAL_CTX[1].store(0, Ordering::Relaxed);
    STOP_OBSERVER_LOGGED.store(0, Ordering::Relaxed);
    tracing::info!(
        "intimacy[audio]: armed native 3D ped vocalizations (mood={mood:?}, speed={speed:.2}x, api_verified={})",
        speech_api_verified()
    );
}

/// Updates mood/pacing when switching positions mid-scene (cuts stale vocalizations smoothly on next tick).
pub fn update_stage(
    stage_id: &str,
    stage_label: &str,
    oral_mouth_open: f32,
    oral_role: OralRole,
    speed: f32,
    now_ms: u64,
) {
    let mood = VocalMood::classify(stage_id, stage_label, oral_mouth_open);
    if let Ok(mut s) = STATE.lock() {
        if !s.active {
            return;
        }
        let mood_changed = s.mood != mood || s.oral_role != oral_role;
        s.mood = mood;
        s.oral_role = oral_role;
        s.speed = speed.clamp(0.4, 2.5);
        // Pull actor1 in promptly on any position change (never leave her waiting out a stale 2-3s timer).
        let cap1 = now_ms.saturating_add(220);
        if s.next_actor1_ms > cap1 {
            s.next_actor1_ms = cap1;
        }
        if mood_changed {
            let cap0 = now_ms.saturating_add(950);
            if s.next_actor0_ms > cap0 {
                s.next_actor0_ms = cap0;
            }
        }
    }
}

/// Updates playback speed scalar when the user adjusts speed (`+`/`-` or `LB+D-Pad Up/Down`).
pub fn update_speed(speed: f32) {
    if let Ok(mut s) = STATE.lock() {
        s.speed = speed.clamp(0.4, 2.5);
    }
}

/// Requests immediate clean stop of all active intimacy vocalizations on the main/script thread.
pub fn request_stop_scene_audio() {
    if let Ok(mut s) = STATE.lock() {
        if s.active || s.banks_pinned || s.handle0.0[0] != 0 || s.handle1.0[0] != 0 {
            s.active = false;
            s.pending_stop = true;
        }
    }
}

/// Returns `true` if `tick_on_main_thread` has active vocalizations or a pending stop to drain.
pub fn has_work() -> bool {
    STATE.try_lock().map(|s| s.active || s.pending_stop).unwrap_or(false)
}

/// Resolves a `SpeechHandle` (`0x1451DC190`) to check if its speech instance is still live.
unsafe fn is_handle_playing(b: usize, handle: &SpeechHandle) -> bool {
    if handle.0[0] == 0 {
        return false;
    }
    unsafe {
        let resolve: unsafe extern "win64" fn(u64) -> usize = std::mem::transmute(b + RVA_SPEECH_HANDLE_RESOLVE);
        is_valid_ptr(resolve(handle.0[0]))
    }
}

/// Stops any live speech instance referenced by `handle` and releases the handle cleanly.
unsafe fn stop_and_release_handle(b: usize, handle: &mut SpeechHandle) {
    if handle.0[0] != 0 {
        unsafe {
            let resolve: unsafe extern "win64" fn(u64) -> usize = std::mem::transmute(b + RVA_SPEECH_HANDLE_RESOLVE);
            let live = resolve(handle.0[0]);
            if is_valid_ptr(live) {
                let stop: unsafe extern "win64" fn(usize, u32) = std::mem::transmute(b + RVA_STOP_SPEECH_HANDLE);
                stop(live, 0);
            }
            let dtor: unsafe extern "win64" fn(*mut SpeechHandle) = std::mem::transmute(b + RVA_SPEECH_HANDLE_DTOR);
            dtor(handle as *mut SpeechHandle);
        }
    }
    handle.0 = [0, 0];
}

/// Queries `audWaveSlot::GetLoadStatus()` (`vtable + 0x30`, verified at `0x14585F590`):
/// `0 = Empty`, `1 = Failed`, `2 = Loading`, `3 = Loaded`, or `-1` if handle/slot is invalid.
unsafe fn slot_load_status(b: usize, slot_handle: u32) -> i32 {
    if slot_handle == INVALID_SLOT_HANDLE {
        return -1;
    }
    unsafe {
        let get_slot: unsafe extern "win64" fn(u32) -> usize = std::mem::transmute(b + RVA_SPEECH_GET_WAVE_SLOT);
        let slot = get_slot(slot_handle);
        if !is_valid_ptr(slot) {
            return -1;
        }
        let Some(vt) = rd::<usize>(slot).filter(|&p| is_valid_ptr(p)) else { return -1 };
        let Some(fn_ptr) = rd::<usize>(vt + 0x30).filter(|&p| is_valid_ptr(p)) else { return -1 };
        let get_status: unsafe extern "win64" fn(usize) -> i32 = std::mem::transmute(fn_ptr);
        get_status(slot)
    }
}

/// Formats a `LiveSpeech*` snapshot safely (no dereference of `inner_handle`) for live diagnostics.
unsafe fn log_live_snapshot(b: usize, prefix: &str, live: usize) {
    unsafe {
        let state = rd::<u32>(live + 0x214).unwrap_or(0);
        let bmode = rd::<u32>(live + 0x1F8).unwrap_or(0);
        let stype = rd::<u32>(live + 0x1F4).unwrap_or(0);
        let pslot = rd::<u32>(live + 0x1EC).unwrap_or(INVALID_SLOT_HANDLE);
        let wslot = rd::<u32>(live + 0xA0).unwrap_or(INVALID_SLOT_HANDLE);
        let wslot_st = slot_load_status(b, wslot);
        let snd = rd::<usize>(live + 0x1C8).unwrap_or(0);
        if is_valid_ptr(snd) {
            let vt = rd::<usize>(snd).unwrap_or(0);
            let kind = if vt == b + RVA_SPEECH_SOUND_VTABLE_WAVE {
                "Wave(Type2)"
            } else if vt == b + RVA_SPEECH_SOUND_VTABLE_DUMMY {
                "Dummy(Type3)"
            } else {
                "Other"
            };
            let tid = rd::<u32>(snd + 0xA84).unwrap_or(0);
            let flags = rd::<u8>(snd + 0xA8D).unwrap_or(0);
            let bank = rd::<u32>(snd + 0xA1C).unwrap_or(0);
            let voice = rd::<u32>(snd + 0xA30).unwrap_or(0);
            let wave_hash = rd::<u32>(snd + 0xA38).unwrap_or(0);
            let ctx = rd::<u32>(snd + 0xA3C).unwrap_or(0);
            let var = rd::<u32>(snd + 0xA40).unwrap_or(0);
            let inner_h = rd::<u32>(snd + 0x1C8).unwrap_or(0);
            tracing::info!(
                "intimacy[audio]: {prefix} '{}' state={state} bmode={bmode} stype={stype} kind={kind} started={} flags_d={flags:#x} timer={tid} bank={bank:#x} voice={voice:#x} var={var} wave={wave_hash:#x} inner_h={inner_h:#x} pslot={pslot:#x} wslot={wslot:#x}(st={wslot_st})",
                context_name(ctx),
                flags & 1
            );
        } else {
            tracing::info!(
                "intimacy[audio]: {prefix} state={state} bmode={bmode} stype={stype} snd=0 pslot={pslot:#x} wslot={wslot:#x}(st={wslot_st})"
            );
        }
    }
}

/// Read-only observer detour of `StopLiveSpeech(live_speech: usize, reason: u32)` (`0x1409A11B0`).
/// Logs the exact engine stop `reason` (`1=State5/IsPlaying=false`, `3=InitFail`, `4=PrepareFail`,
/// `5=DelayedPlayFail`, `6=SpeechPlay/PrePlayFail`, `0xb=PriorityEvict`, `0=ExplicitStop`) and live
/// state strictly for our 5 intimacy vocalization contexts before calling `orig(live, reason)`.
pub extern "win64" fn hook_stop_live_speech(live: usize, reason: u32) {
    // Only log unexpected early stops (`reason != 1`); `reason == 1` is normal wave completion.
    if reason != 1 {
        let b = base();
        if b != 0 && is_valid_ptr(live) {
            unsafe {
                let pre_state = rd::<u32>(live + 0x214).unwrap_or(6);
                if pre_state != 6 {
                    let snd = rd::<usize>(live + 0x1C8).unwrap_or(0);
                    if is_valid_ptr(snd) {
                        let ctx = rd::<u32>(snd + 0xA3C).unwrap_or(0);
                        if is_intimacy_speech_context(ctx) {
                            let n = STOP_OBSERVER_LOGGED.fetch_add(1, Ordering::Relaxed);
                            if n < 6 {
                                let tag = format!("STOP(reason={reason:#x}/{reason})");
                                log_live_snapshot(b, &tag, live);
                            }
                        }
                    }
                }
            }
        }
    }
    let orig_addr = ORIG_STOP_LIVE_SPEECH.load(Ordering::Acquire);
    if orig_addr != 0 {
        let orig: extern "win64" fn(usize, u32) = unsafe { std::mem::transmute(orig_addr) };
        orig(live, reason);
    }
}

/// Logs the live post-`0x4b` progression of a speech handle (`[live + 0x214]` state `1..6`,
/// `SoundType2` Wave vs `SoundType3` Dummy vtable, `[sound + 0xA84]` timer_id, `[sound + 0xA8D]` started flag).
/// When `handle.0[0] == 0`, reads `handle.0[1]` written by `SpeechHandle_OnLiveDestroyed` (`0x1408DDE10`):
/// low 32 bits = exact `stop_reason`, high 32 bits = `stop_time_ms`.
unsafe fn log_live_handle_probe(b: usize, label: &str, handle: &SpeechHandle) {
    if handle.0[0] == 0 {
        let stop_reason = (handle.0[1] & 0xFFFF_FFFF) as u32;
        let stop_time_ms = (handle.0[1] >> 32) as u32;
        tracing::info!(
            "intimacy[audio]: probe {label} handle=0 (cleared: stop_reason={stop_reason:#x}/{stop_reason}, stop_t={stop_time_ms})"
        );
        return;
    }
    unsafe {
        let resolve: unsafe extern "win64" fn(u64) -> usize = std::mem::transmute(b + RVA_SPEECH_HANDLE_RESOLVE);
        let live = resolve(handle.0[0]);
        if !is_valid_ptr(live) {
            let raw_live = handle.0[0] as usize;
            let raw_reason = if is_valid_ptr(raw_live) { rd::<u32>(raw_live + 0x218).unwrap_or(0) } else { 0 };
            tracing::info!(
                "intimacy[audio]: probe {label} live=0 (state=6 stopped, reason={raw_reason:#x}/{raw_reason})"
            );
            return;
        }
        let tag = format!("probe {label}");
        log_live_snapshot(b, &tag, live);
    }
}

/// Allocates wave slots via `RVA_SPEECH_REQUEST_BANK` (`0x14582DFC0`) AND triggers real AWC bank
/// streaming into RAM via `RVA_SPEECH_LOAD_BANK` (`0x14585F530`, matching `0x141E00454` & `0x144127196`)
/// for `lucia_01`, `lucia_02`, `jason_01`, and `jason_02`.
unsafe fn pin_vofx_banks_on_main_thread(b: usize, pinned_ok: &mut [bool; 4], bank_status: &mut [i32; 4]) {
    unsafe {
        let get_bank_id: unsafe extern "win64" fn(*mut u32, *const u32, *const u32) =
            std::mem::transmute(b + RVA_SPEECH_GET_BANK_ID);
        let request_bank: unsafe extern "win64" fn(*mut BankSlotRef, u32, *const BankFlagsArray) -> u32 =
            std::mem::transmute(b + RVA_SPEECH_REQUEST_BANK);
        let load_bank: unsafe extern "win64" fn(*mut BankSlotRef) = std::mem::transmute(b + RVA_SPEECH_LOAD_BANK);
        let ctx = CTX_MOAN_INTIMATE;
        let flags_arr = BankFlagsArray {
            ptr: &raw const PIN_BANK_FLAGS_VALUE,
            count_cap: 0x0002_0001,
            pad: 0,
        };
        let mut summary = String::new();
        for i in 0..4 {
            let voice = PINNED_BANK_VOICES[i];
            let mut bank_id: u32 = u32::MAX;
            get_bank_id(&mut bank_id, &voice, &ctx);
            let slot_ref = (&raw mut PINNED_BANK_REFS[i]) as *mut BankSlotRef;
            (*slot_ref).bank_id = bank_id;
            let rc = if bank_id < 0xFFFF_FFFD {
                request_bank(slot_ref, bank_id, &flags_arr)
            } else {
                2
            };
            let handle = (*slot_ref).slot_handle;
            let ok = handle != INVALID_SLOT_HANDLE;
            if ok {
                load_bank(slot_ref);
            }
            let st = if ok { slot_load_status(b, handle) } else { -1 };
            pinned_ok[i] = ok;
            bank_status[i] = st;
            if i > 0 {
                summary.push_str(", ");
            }
            summary.push_str(&format!("{}(bank={bank_id:#x},rc={rc},slot={handle:#x},st={st})", PINNED_BANK_NAMES[i]));
        }
        tracing::info!("intimacy[audio]: pinned & loading VOFX wave banks -> {summary}");
    }
}

/// Polls load status on all 4 pinned VOFX wave slots (`3 = Loaded`). Re-triggers `RVA_SPEECH_LOAD_BANK`
/// if a slot is still `0 = Empty`, and returns `(lucia_ready, jason_ready, all_ready)`.
unsafe fn poll_vofx_bank_status(b: usize, pinned_ok: &[bool; 4], bank_status: &mut [i32; 4]) -> (bool, bool, bool) {
    unsafe {
        let load_bank: unsafe extern "win64" fn(*mut BankSlotRef) = std::mem::transmute(b + RVA_SPEECH_LOAD_BANK);
        for i in 0..4 {
            if !pinned_ok[i] {
                bank_status[i] = -1;
                continue;
            }
            let slot_ref = (&raw mut PINNED_BANK_REFS[i]) as *mut BankSlotRef;
            let handle = (*slot_ref).slot_handle;
            let mut st = slot_load_status(b, handle);
            if st == 0 {
                load_bank(slot_ref);
                st = slot_load_status(b, handle);
            }
            bank_status[i] = st;
        }
    }
    let lucia_ready = bank_status[0] == 3 || bank_status[1] == 3;
    let jason_ready = bank_status[2] == 3 || bank_status[3] == 3;
    let all_ready = (0..4).all(|i| !pinned_ok[i] || bank_status[i] == 3);
    (lucia_ready, jason_ready, all_ready)
}

/// Releases all 4 pinned VOFX wave slots (`0x14068AE90`) cleanly back to GTA 6 when the scene stops.
unsafe fn release_vofx_banks_on_main_thread(b: usize, pinned_ok: &mut [bool; 4], bank_status: &mut [i32; 4]) {
    unsafe {
        let release_bank: unsafe extern "win64" fn(*mut BankSlotRef) =
            std::mem::transmute(b + RVA_SPEECH_RELEASE_BANK);
        for i in 0..4 {
            let slot_ref = (&raw mut PINNED_BANK_REFS[i]) as *mut BankSlotRef;
            if (*slot_ref).slot_handle != INVALID_SLOT_HANDLE {
                release_bank(slot_ref);
            }
            (*slot_ref).bank_id = u32::MAX;
            pinned_ok[i] = false;
            bank_status[i] = -1;
        }
    }
}

/// Triggers a single native 3D ped vocalization via `PlayPedSpeech` (`0x141799F00`).
/// Must be called ONLY on the main/script thread (`hook_scr_update_all`).
unsafe fn play_ped_vocalization(
    b: usize,
    ped: usize,
    context_hash: u32,
    voice_hash: u32,
    pinned_slot_handle: u32,
    handle: &mut SpeechHandle,
) -> i32 {
    if !is_ped_live(ped) {
        return -1;
    }
    unsafe {
        let params_ctor: unsafe extern "win64" fn(*mut u8) -> *mut u8 =
            std::mem::transmute(b + RVA_SPEECH_INIT_PARAMS_CTOR);
        let set_params: unsafe extern "win64" fn(*mut u8, u32) = std::mem::transmute(b + RVA_SPEECH_SET_PARAMS);
        let play_ped_speech: unsafe extern "win64" fn(usize, *mut u8, *mut SpeechHandle) -> i32 =
            std::mem::transmute(b + RVA_PLAY_PED_SPEECH);
        let params_sub_dtor: unsafe extern "win64" fn(*mut u8) = std::mem::transmute(b + RVA_SPEECH_INIT_PARAMS_DTOR);
        let sys_free: unsafe extern "win64" fn(usize) = std::mem::transmute(b + RVA_SYS_MEM_FREE);
        let handle_ctor: unsafe extern "win64" fn(*mut SpeechHandle) = std::mem::transmute(b + RVA_SPEECH_HANDLE_CTOR);

        // Release any previous handle slot before initiating a new line.
        if handle.0[0] != 0 {
            stop_and_release_handle(b, handle);
        }
        handle_ctor(handle as *mut SpeechHandle);

        let mut params = SpeechInitParams([0u8; 0x240]);
        let p = params.0.as_mut_ptr();
        params_ctor(p);
        set_params(p, SPEECH_PARAMS_FORCE);

        // Populate verified `audSpeechInitParams` fields (`0x142AAA9E0`, `0x144123170`, `0x1407D2078`).
        // Bind our resident `st=3` wave slot directly into `[+0x48]` (`[live + 0x1EC]` -> `PrepCheck2` `0x142A94480`).
        if pinned_slot_handle != INVALID_SLOT_HANDLE {
            (p.add(OFF_PARAMS_PINNED_SLOT) as *mut u32).write_unaligned(pinned_slot_handle);
        }
        // Clear the `[+0x80]` collision bitmask (`ctor` sets `0xFF`) so Mandy's moans play simultaneously
        // without hitting `rc=0x1f` (`0x142A90741`) against her paused Pipework line on Run #1.
        *p.add(OFF_PARAMS_COLLISION_MASK) = 0;
        (p.add(OFF_PARAMS_CONTEXT_HASH) as *mut u32).write_unaligned(context_hash);
        if voice_hash != 0 {
            (p.add(OFF_PARAMS_VOICE_HASH) as *mut u32).write_unaligned(voice_hash);
        }
        // Keep `[+0x197]` at Rockstar's default `1` so `ComputeSpeechTimerId` (`0x142A9B750`) stays on
        // unpaused `Timer[0]` via `mandy_sink::hook_compute_speech_timer_id` (and preserves `[snd+0xA8D]` bit 7).
        *p.add(OFF_PARAMS_SCRIPT_FLAG) = 1;
        // Allow repeating the same context across consecutive beats (randomizes across the pinned banks/takes),
        // and bypass the per-context probability roll (`0x142A9ACBB`, which otherwise rejects `sigh_low` with `0x3b`).
        *p.add(OFF_PARAMS_ALLOW_REPEAT_A) = 0;
        *p.add(OFF_PARAMS_ALLOW_REPEAT_B) = 0;
        *p.add(OFF_PARAMS_SKIP_PROB_ROLL) = 1;

        let rc = play_ped_speech(ped, p, handle as *mut SpeechHandle);

        // Exact destructor sequence verified at `0x140E80FC8..0x140E80FF1`.
        params_sub_dtor(p.add(OFF_PARAMS_SUB_DTOR));
        if rd::<u16>(p as usize + OFF_PARAMS_BUF_FLAG).unwrap_or(0) != 0 {
            if let Some(buf) = rd::<usize>(p as usize + OFF_PARAMS_BUF_PTR).filter(|&ptr| is_valid_ptr(ptr)) {
                sys_free(buf);
            }
        }

        rc
    }
}

/// Runs once per frame on the main/script thread (`mandy_sink::hook_scr_update_all`).
/// Drains pending stops immediately and triggers rhythm-paced native vocalizations for both actors.
pub fn tick_on_main_thread(now_ms: u64) {
    let b = base();
    if b == 0 || !speech_api_verified() {
        return;
    }
    let Ok(mut s) = STATE.try_lock() else {
        return;
    };

    if s.pending_stop || (!s.active && (s.banks_pinned || s.handle0.0[0] != 0 || s.handle1.0[0] != 0)) {
        unsafe {
            let st = &mut *s;
            stop_and_release_handle(b, &mut st.handle0);
            stop_and_release_handle(b, &mut st.handle1);
            if st.banks_pinned {
                release_vofx_banks_on_main_thread(b, &mut st.pinned_ok, &mut st.bank_status);
                st.banks_pinned = false;
            }
        }
        s.pending_stop = false;
        s.banks_ready_logged = false;
        tracing::info!(
            "intimacy[audio]: stopped native vocalizations & released VOFX banks cleanly (played_ok={}, played_fail={})",
            s.played_ok,
            s.played_fail
        );
        return;
    }

    if !s.active || !AUDIO_ENABLED.load(Ordering::Relaxed) {
        return;
    }

    // Reserve & stream 2 Lucia + 2 Jason VOFX banks into GTA 6's wave slots on the first main-thread tick.
    if !s.banks_pinned {
        let mut pinned_ok = s.pinned_ok;
        let mut bank_status = s.bank_status;
        unsafe { pin_vofx_banks_on_main_thread(b, &mut pinned_ok, &mut bank_status) };
        s.pinned_ok = pinned_ok;
        s.bank_status = bank_status;
        s.banks_pinned = true;
        s.banks_pin_ms = now_ms;
    }

    // Poll wave-slot load completion (`3 = Loaded`) until all 4 banks are resident in RAM.
    let (mut lucia_ready, mut jason_ready) = (s.bank_status[0] == 3 || s.bank_status[1] == 3, s.bank_status[2] == 3 || s.bank_status[3] == 3);
    if !s.banks_ready_logged {
        let pinned_ok = s.pinned_ok;
        let mut bank_status = s.bank_status;
        let (lr, jr, all_ready) = unsafe { poll_vofx_bank_status(b, &pinned_ok, &mut bank_status) };
        s.bank_status = bank_status;
        lucia_ready = lr;
        jason_ready = jr;
        let elapsed = now_ms.saturating_sub(s.banks_pin_ms);
        if all_ready || elapsed >= 2500 {
            s.banks_ready_logged = true;
            tracing::info!(
                "intimacy[audio]: VOFX banks ready (+{elapsed}ms) -> lucia_01=st{}, lucia_02=st{}, jason_01=st{}, jason_02=st{}",
                s.bank_status[0],
                s.bank_status[1],
                s.bank_status[2],
                s.bank_status[3]
            );
        }
    }
    let pin_timeout_ok = now_ms.saturating_sub(s.banks_pin_ms) >= 2500;

    // Live handle-state telemetry (~200ms after first 2 plays per actor) to prove SoundType2 Wave + state=4 Playing.
    if s.probe1_at_ms != 0 && now_ms >= s.probe1_at_ms {
        s.probe1_at_ms = 0;
        unsafe { log_live_handle_probe(b, "actor1", &s.handle1) };
    }
    if s.probe0_at_ms != 0 && now_ms >= s.probe0_at_ms {
        s.probe0_at_ms = 0;
        unsafe { log_live_handle_probe(b, "actor0", &s.handle0) };
    }

    // Actor 1 (Mandy / female partner — loaded `lucia_01`/`lucia_02` native VOFX)
    if s.actor1 != 0 && (lucia_ready || pin_timeout_ok) && now_ms >= s.next_actor1_ms {
        let still_playing = unsafe { is_handle_playing(b, &s.handle1) };
        if still_playing {
            // Let the current breath/moan finish cleanly before scheduling the next beat.
            s.next_actor1_ms = now_ms.saturating_add(160);
        } else {
            let (ctx, delay) = if s.logged_ok1 == 0 {
                // Guarantee Mandy's very first vocalization is an unmistakable moan (never a tiny 200ms kiss).
                let (_, d) = s.pick_context_and_delay(true);
                (CTX_MOAN_INTIMATE, d)
            } else {
                s.pick_context_and_delay(true)
            };
            let (voice, bank_idx) = s.pick_pinned_voice(true);
            let pinned_slot = if s.bank_status[bank_idx] == 3 {
                unsafe { PINNED_BANK_REFS[bank_idx].slot_handle }
            } else {
                INVALID_SLOT_HANDLE
            };
            let ped = s.actor1;
            let rc = unsafe { play_ped_vocalization(b, ped, ctx, voice, pinned_slot, &mut s.handle1) };
            s.next_actor1_ms = now_ms.saturating_add(if rc == 0x1F { 450 } else { delay });
            if is_play_speech_ok(rc) {
                s.played_ok += 1;
                LAST_VOCAL_MS[1].store(now_ms, Ordering::Relaxed);
                LAST_VOCAL_CTX[1].store(ctx, Ordering::Relaxed);
                if s.probed1 < 3 {
                    s.probed1 += 1;
                    s.probe1_at_ms = now_ms.saturating_add(220);
                    unsafe { log_live_handle_probe(b, "actor1@t0", &s.handle1) };
                }
                if s.logged_ok1 < 6 {
                    s.logged_ok1 += 1;
                    tracing::info!(
                        "intimacy[audio]: actor1 PLAYED '{}' ({ctx:#x}, voice={voice:#x}) rc={rc:#x} next=+{delay}ms",
                        context_name(ctx)
                    );
                }
            } else {
                s.played_fail += 1;
                if now_ms.saturating_sub(s.last_fail_log_ms) >= 3000 {
                    s.last_fail_log_ms = now_ms;
                    tracing::warn!(
                        "intimacy[audio]: actor1 PlayPedSpeech '{}' ({ctx:#x}, voice={voice:#x}) failed rc={rc:#x} ({rc})",
                        context_name(ctx)
                    );
                }
            }
        }
    }

    // Actor 0 (Jason — loaded `jason_01`/`jason_02` native VOFX)
    if s.actor0 != 0 && (jason_ready || pin_timeout_ok) && now_ms >= s.next_actor0_ms {
        let still_playing = unsafe { is_handle_playing(b, &s.handle0) };
        if still_playing {
            s.next_actor0_ms = now_ms.saturating_add(180);
        } else {
            let (ctx, delay) = s.pick_context_and_delay(false);
            let (voice, bank_idx) = s.pick_pinned_voice(false);
            let pinned_slot = if s.bank_status[bank_idx] == 3 {
                unsafe { PINNED_BANK_REFS[bank_idx].slot_handle }
            } else {
                INVALID_SLOT_HANDLE
            };
            let ped = s.actor0;
            let rc = unsafe { play_ped_vocalization(b, ped, ctx, voice, pinned_slot, &mut s.handle0) };
            s.next_actor0_ms = now_ms.saturating_add(if rc == 0x1F { 450 } else { delay });
            if is_play_speech_ok(rc) {
                s.played_ok += 1;
                LAST_VOCAL_MS[0].store(now_ms, Ordering::Relaxed);
                LAST_VOCAL_CTX[0].store(ctx, Ordering::Relaxed);
                if s.probed0 < 3 {
                    s.probed0 += 1;
                    s.probe0_at_ms = now_ms.saturating_add(220);
                    unsafe { log_live_handle_probe(b, "actor0@t0", &s.handle0) };
                }
                if s.logged_ok0 < 6 {
                    s.logged_ok0 += 1;
                    tracing::info!(
                        "intimacy[audio]: actor0 PLAYED '{}' ({ctx:#x}, voice={voice:#x}) rc={rc:#x} next=+{delay}ms",
                        context_name(ctx)
                    );
                }
            } else {
                s.played_fail += 1;
                if now_ms.saturating_sub(s.last_fail_log_ms) >= 3000 {
                    s.last_fail_log_ms = now_ms;
                    tracing::warn!(
                        "intimacy[audio]: actor0 PlayPedSpeech '{}' ({ctx:#x}, voice={voice:#x}) failed rc={rc:#x} ({rc})",
                        context_name(ctx)
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mood_classification_matches_all_stage_types() {
        assert_eq!(VocalMood::classify("01_kiss_foreplay", "Standing Kiss & Foreplay", 0.0), VocalMood::ForeplayKiss);
        assert_eq!(VocalMood::classify("02_kneel_oral", "Kneeling Oral", 1.0), VocalMood::Oral);
        assert_eq!(VocalMood::classify("03_missionary_slow", "Missionary (Slow)", 0.0), VocalMood::SlowSex);
        assert_eq!(VocalMood::classify("04_missionary_fast", "Missionary (Fast)", 0.0), VocalMood::FastSex);
        assert_eq!(VocalMood::classify("05_mating_press", "Mating Press", 0.0), VocalMood::FastSex);
        assert_eq!(VocalMood::classify("06_cowgirl", "Cowgirl", 0.0), VocalMood::FastSex);
        assert_eq!(VocalMood::classify("08_doggystyle_slow", "Doggystyle (Slow)", 0.0), VocalMood::SlowSex);
        assert_eq!(VocalMood::classify("09_doggystyle_fast", "Doggystyle (Fast)", 0.0), VocalMood::FastSex);
        assert_eq!(VocalMood::classify("10_spooning", "Spooning Embrace", 0.0), VocalMood::SlowSex);
    }

    #[test]
    fn timer0_allowlist_covers_only_intimacy_contexts() {
        assert!(is_intimacy_speech_context(CTX_MOAN_INTIMATE));
        assert!(is_intimacy_speech_context(CTX_KISS));
        assert!(is_intimacy_speech_context(CTX_LAUGH_INTIMATE));
        assert!(is_intimacy_speech_context(CTX_SIGH_LOW));
        assert!(is_intimacy_speech_context(CTX_SIGH_HIGH));
        assert!(!is_intimacy_speech_context(0));
        assert!(!is_intimacy_speech_context(0x1234_5678));
    }

    #[test]
    fn partial_context_hashes_match_finalized_joaat() {
        fn finalize(mut h: u32) -> u32 {
            h = h.wrapping_add(h << 3);
            h ^= h >> 11;
            h.wrapping_add(h << 15)
        }
        assert_eq!(CTX_MOAN_INTIMATE, 0x273A_9A3C);
        assert_eq!(finalize(CTX_MOAN_INTIMATE), 0x07FB_CDF1);
        assert_eq!(CTX_KISS, 0xB792_0F83);
        assert_eq!(finalize(CTX_KISS), 0x7C11_0FCA);
        assert_eq!(CTX_LAUGH_INTIMATE, 0xBFAF_2EE6);
        assert_eq!(finalize(CTX_LAUGH_INTIMATE), 0x3EC0_0302);
        assert_eq!(CTX_SIGH_LOW, 0xA253_938A);
        assert_eq!(finalize(CTX_SIGH_LOW), 0x0DD6_31DF);
        assert_eq!(CTX_SIGH_HIGH, 0xCFAB_0C82);
        assert_eq!(finalize(CTX_SIGH_HIGH), 0xB588_D0FC);

        // Verify all 8 VOFX voice bank hashes match finalized joaat("lucia_01..04") / joaat("jason_01..04")
        let lucia_names = ["lucia_01", "lucia_02", "lucia_03", "lucia_04"];
        let jason_names = ["jason_01", "jason_02", "jason_03", "jason_04"];
        for (i, nm) in lucia_names.iter().enumerate() {
            assert_eq!(VOICE_LUCIA_VOFX[i], finalize(partial_joaat(nm)));
        }
        for (i, nm) in jason_names.iter().enumerate() {
            assert_eq!(VOICE_JASON_VOFX[i], finalize(partial_joaat(nm)));
        }
    }

    #[test]
    fn play_speech_ok_range_matches_binary() {
        assert!(!is_play_speech_ok(0x4A));
        assert!(is_play_speech_ok(0x4B));
        assert!(is_play_speech_ok(0x4F));
        assert!(!is_play_speech_ok(0x50));
        assert!(!is_play_speech_ok(-1));
    }
}
