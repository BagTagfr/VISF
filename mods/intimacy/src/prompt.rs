//! Native GTA 6 bottom-right `CUiPrompt` interaction button prompts for Mandy's crib hangout
//! (`"Spend Time With Mandy"` on `INPUT_CONTEXT_Y` and `"Send Mandy Home"` on `INPUT_CONTEXT_X`).
//!
//! Uses GTA 6's exact native `CPromptSystem` (`0x09E2_5800`) + `CUiPrompt` (`0xD00` bytes allocated via
//! `rage::operator new` `0x04F9_7130`), zero external overlays and zero `scrThread` dependency.
//! Input activation is read directly from each prompt's own `CStandardPromptMode` (`[prompt + 0xC40]`),
//! updated every frame by GTA 6's `CPromptSystem` (`0x14042D460` -> `0x14042D5D0` -> `0x14042D670`) from
//! live `CControl` state — so whatever keycap or controller button GTA 6 displays (custom `controls.ini`
//! `F`/`E`/`B`/`MOUSE3`, default keyboard, Xbox, or PlayStation DualSense) works natively.
//! Disjoint unique IDs (`0xBEBE_5201..0xBEBE_5202`) avoid any collision with vanilla prompts or `mod-burglary`.

use std::ffi::CString;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::gamepad;
use crate::keybinds::PadBind;
use crate::math::joaat32 as joaat;
use crate::rva::{BASE, check_bytes, is_valid_ptr, rd};

// Verified game_scarlett_master.exe (1.0.2.1) CUiPrompt RVAs & prologues (live-proven in `mod-burglary`).
const RVA_PROMPT_SYSTEM_PTR: usize = 0x09E2_5800;
const RVA_CONTROL_HASH_MAP: usize = 0x0AB7_7B90;

const RVA_RAGE_ALLOC: usize = 0x04F9_7130;
const ENTRY_RAGE_ALLOC: &[u8] = &[0xBA, 0x10, 0x00, 0x00, 0x00, 0xE9, 0x36, 0x50, 0xE0, 0xFF];

const RVA_UIPROMPT_PARAMS_CTOR: usize = 0x05A7_4910;
const ENTRY_UIPROMPT_PARAMS_CTOR: &[u8] = &[0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x31, 0xFF, 0x48, 0xC7];

const RVA_UIPROMPT_CTOR: usize = 0x0050_ADA0;
const ENTRY_UIPROMPT_CTOR: &[u8] = &[0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x28, 0x48];

const RVA_UIPROMPT_SET_FLAG: usize = 0x0050_8870;
const ENTRY_UIPROMPT_SET_FLAG: &[u8] = &[0x41, 0x89, 0xD1, 0x41, 0xC1, 0xE9, 0x06, 0x4A, 0x8B, 0x84];

const RVA_UIPROMPT_SET_ENABLED: usize = 0x0050_88F0;
const ENTRY_UIPROMPT_SET_ENABLED: &[u8] = &[0xF6, 0x81, 0xC2, 0x00, 0x00, 0x00, 0x20, 0x75, 0x09, 0x48];

const RVA_UIPROMPT_SET_ID: usize = 0x0050_8DB0;
const ENTRY_UIPROMPT_SET_ID: &[u8] = &[0x48, 0x39, 0x91, 0xD0, 0x0B, 0x00, 0x00, 0x75, 0x01, 0xC3];

const RVA_UIPROMPT_ADD_CONTROL: usize = 0x0050_8D50;
const ENTRY_UIPROMPT_ADD_CONTROL: &[u8] = &[0xF6, 0x81, 0x7C, 0x0C, 0x00, 0x00, 0x08, 0x75, 0x09, 0x48];

const RVA_UIPROMPT_SET_STD_MODE: usize = 0x056C_6780;
const ENTRY_UIPROMPT_SET_STD_MODE: &[u8] = &[0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x48, 0x89, 0xCE, 0xB9];

const RVA_UIPROMPT_SET_TEXT_CSTR: usize = 0x056C_6710;
const ENTRY_UIPROMPT_SET_TEXT_CSTR: &[u8] = &[0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x28, 0x48];

const RVA_UIPROMPT_AFTER_SET_TEXT: usize = 0x0050_AC40;
const ENTRY_UIPROMPT_AFTER_SET_TEXT: &[u8] = &[0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x8D, 0x99];

const RVA_UIPROMPT_REGISTER: usize = 0x0050_A080;
const ENTRY_UIPROMPT_REGISTER: &[u8] = &[0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53];

const RVA_CONTROL_HASH_TO_INPUT: usize = 0x00B1_B050;
const ENTRY_CONTROL_HASH_TO_INPUT: &[u8] = &[0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x28, 0x48];

const PRIMARY_Y_HASHES: &[(&str, u32)] = &[
    ("INPUT_CONTEXT_Y", 0xD51B_784F),
    ("INPUT_PICKUP", 0xE636_0A8E),
    ("INPUT_ENTER", 0xCEFD_9220),
    ("INPUT_FRONTEND_Y", 0x7C01_62C0),
];

const SECONDARY_X_HASHES: &[(&str, u32)] = &[
    ("INPUT_CONTEXT_X", 0xE3BF_959B),
    ("INPUT_JUMP", 0xD9D0_E1C0),
    ("INPUT_RELOAD", 0xE30C_D707),
    ("INPUT_FRONTEND_X", 0x6DB8_C62F),
];

/// Active inside GTA 6's `PHONE` input context on Xbox (`A`), DualSense (`Cross`), and KB+M (`Enter`/`Click`).
const PHONE_ACCEPT_HASHES: &[(&str, u32)] = &[
    ("INPUT_CELLPHONE_SELECT", 0xDC26_4018),
    ("INPUT_FRONTEND_ACCEPT", 0xC7B5_340A),
    ("INPUT_FRONTEND_Y", 0x7C01_62C0),
];

/// Non-exit secondary button for inside-car Backseat prompt (`B` / `Circle` on controller),
/// keeping `Y` / `Triangle` 100% free to enter and exit vehicles cleanly.
const CAR_SECONDARY_B_HASHES: &[(&str, u32)] = &[
    ("INPUT_CONTEXT_B", 0x3B24_C470),
    ("INPUT_CONTEXT_A", 0x5181_713D),
    ("INPUT_VEH_CIN_CAM", 0xD3D7_6761),
    ("INPUT_FRONTEND_B", 0xECE6_C475),
];

const PROMPT_ID_SPEND_TIME: u64 = 0x0000_0000_BEBE_5201;
const PROMPT_ID_SEND_HOME: u64 = 0x0000_0000_BEBE_5202;
const PROMPT_ID_PHONE_BOOK: u64 = 0x0000_0000_BEBE_5203;
const PROMPT_ID_FURNITURE: u64 = 0x0000_0000_BEBE_5204;
const PROMPT_ID_CAR_PRIMARY: u64 = 0x0000_0000_BEBE_5205;
const PROMPT_ID_CAR_SECONDARY: u64 = 0x0000_0000_BEBE_5206;
const PROMPT_ID_ESCORT_PRIMARY: u64 = 0x0000_0000_BEBE_5207;
const PROMPT_ID_ESCORT_SECONDARY: u64 = 0x0000_0000_BEBE_5208;
const PROMPT_ID_ESCORT_CANCEL: u64 = 0x0000_0000_BEBE_5209;

const UIPROMPT_SIZE: usize = 0xD00;
/// `CUiPrompt::m_controls` (`ControlEntry[4]` at `+0x30..+0x3F`, `count: i32` at `+0x40`),
/// verified directly in `CUiPrompt::AddControl` (`0x140508D50` -> `0x140508EF0`).
const UIPROMPT_CONTROLS_OFF: usize = 0x30;
const UIPROMPT_CONTROL_COUNT_OFF: usize = 0x40;
const UIPROMPT_TEXT_OFF: usize = 0xB50;
const UIPROMPT_DIRTY_OFF: usize = 0x124;
/// `CUiPrompt::m_sortOrder` (`i32`), cached by `FillHudData` (`0x14047E55C`); set to `0x7FFF_FFFF` to force recompute.
const UIPROMPT_SORT_ORDER_CACHE_OFF: usize = 0xBF8;
/// `CUiPrompt::m_explicitSortOrder` (`i32`), read by `FillHudData` (`0x14047E651`) when `[prompt + 0xC04] == 1`.
const UIPROMPT_EXPLICIT_ORDER_OFF: usize = 0xC00;
/// `CUiPrompt::m_useExplicitSortOrder` (`u8`), checked (`== 1`) by `FillHudData` (`0x14047E5FC`).
const UIPROMPT_USE_EXPLICIT_ORDER_OFF: usize = 0xC04;
/// `CUiPrompt::m_mode` (`CStandardPromptMode*`), stored by `CUiPrompt::SetMode` (`0x14050AD72`).
const UIPROMPT_MODE_OFF: usize = 0xC40;
/// `CUiPrompt::m_controlSlotMask` (`u16`), written as `1 << slot_idx` by `CUiPrompt::SetSlot` (`0x140509FB0`)
/// and read by `CPromptSystem::GetControlSlot` (`0x1406F9FE6`) when `FLAG_ALLOW_CONCURRENT_MODES` (bit 13) is set:
/// `1` -> `stack_70[0]` and `2` -> `stack_70[1]` coexist in `ResolveControlBucket` (`0x1406FA844..0x1406FA871`)
/// while cleanly evicting exclusive vanilla prompts in `stack_70[2..3]`.
const UIPROMPT_CONTROL_SLOT_MASK_OFF: usize = 0xC7A;
/// `CUiPrompt::m_runtimeFlags` (`u8`), bit `0x02` triggers `CPromptSystem::BeginFrame` (`0x14097C340` -> `0x1456E1B90`)
/// to rebuild all control buckets cleanly after live control updates.
const UIPROMPT_RUNTIME_FLAGS_OFF: usize = 0xC7C;
const UIPROMPT_RUNTIME_FLAG_DIRTY_BUCKETS: u8 = 0x02;
const SORT_ORDER_UNSET: i32 = 0x7FFF_FFFF;
/// `CStandardPromptMode::m_controlBits` (`u8`, bit 0 = control 0 pressed in `CControl`, set by `0x14042D744`).
const STD_MODE_PRESSED_BITS_OFF: usize = 0x10;
/// `CStandardPromptMode::m_progress` (`f32`, set to `1.0` on press by `0x14042D5B2`).
const STD_MODE_PROGRESS_OFF: usize = 0x14;
const FLAG_VISIBLE: u32 = 0;
const FLAG_SCRIPT: u32 = 1;
/// Native GTA 6 `CUiPrompt` flag bit 13 (`1ULL << 13 = 0x2000`, `0xC1 & 0x20`), verified in
/// `CPromptSystem::AddCandidate -> 0x1406F9EE0` (`0x1406F9F0B`) & `ResolveControlBucket` (`0x1406FA844..0x1406FA871`):
/// routes the prompt through `GetControlSlot` (`[prompt + 0xC7A]`) so slot `1` and slot `2` coexist natively
/// in the same physical-button bucket while still competing against and evicting conflicting vanilla prompts.
const FLAG_ALLOW_CONCURRENT_MODES: u32 = 13;
const FLAG_IGNORE_DISABLED_CONTROL: u32 = 61;

#[repr(C, align(16))]
struct AlignedPromptParams {
    bytes: [u8; 0xC0],
}

#[inline]
fn effective_crib_pad(slot_idx: usize, bind: PadBind) -> PadBind {
    if bind == PadBind::NONE {
        PadBind::single(if slot_idx == 0 { gamepad::BTN_Y } else { gamepad::BTN_X })
    } else {
        bind
    }
}

/// True when the two simultaneous crib prompts share at least one physical controller button
/// (e.g. `LB+Y` + `LB+X` sharing `LB`, or `LT+Y` + `Y` sharing `Y`), requiring GTA 6's native
/// 2-slot bucket coexistence (`FLAG_ALLOW_CONCURRENT_MODES` bit 13 + `CUiPrompt+0xC7A` = `1`/`2`)
/// so `ResolveControlBucket` renders both full multi-button prompts together while evicting vanilla conflicts.
#[inline]
pub fn slots_share_physical_button(primary: PadBind, secondary: PadBind) -> bool {
    let eff0 = effective_crib_pad(0, primary);
    let eff1 = effective_crib_pad(1, secondary);
    ((eff0.modifier | eff0.button) & (eff1.modifier | eff1.button)) != 0
}

/// Native `CUiPrompt+0xC7A` control slot bitmask (`1` -> `stack_70[0]`, `2` -> `stack_70[1]`, `0` -> exclusive).
#[inline]
fn control_slot_mask(slot_idx: usize, allow_shared: bool) -> u16 {
    if allow_shared && slot_idx < 2 {
        1u16 << slot_idx
    } else {
        0
    }
}

#[derive(Default)]
struct PromptSlot {
    ptr: usize,
    visible: bool,
    prev_pressed: bool,
    /// Requires observing the bound control released at least once after becoming visible so holding
    /// `F`/`Y` to exit a vehicle near Mandy never accidentally fires the prompt on frame 1.
    armed_release: bool,
    last_text: String,
    last_pad_bind: Option<PadBind>,
    /// Whether GTA 6's native 2-slot coexistence (`FLAG_ALLOW_CONCURRENT_MODES` bit 13 + `0xC7A`) is active.
    shared_control: bool,
    /// Number of active controls currently written at `[ptr + 0x30]` (`1` or `2`).
    ctrl_count: u8,
    /// True when `[ptr + 0x30]` enforces the player's full `PadBind`.
    pad_matched: bool,
}

struct PromptManager {
    init_attempted: bool,
    prologues_ok: bool,
    slots: [PromptSlot; 9],
}

impl PromptManager {
    const fn new() -> Self {
        Self {
            init_attempted: false,
            prologues_ok: false,
            slots: [
                PromptSlot {
                    ptr: 0,
                    visible: false,
                    prev_pressed: false,
                    armed_release: false,
                    last_text: String::new(),
                    last_pad_bind: None,
                    shared_control: false,
                    ctrl_count: 1,
                    pad_matched: true,
                },
                PromptSlot {
                    ptr: 0,
                    visible: false,
                    prev_pressed: false,
                    armed_release: false,
                    last_text: String::new(),
                    last_pad_bind: None,
                    shared_control: false,
                    ctrl_count: 1,
                    pad_matched: true,
                },
                PromptSlot {
                    ptr: 0,
                    visible: false,
                    prev_pressed: false,
                    armed_release: false,
                    last_text: String::new(),
                    last_pad_bind: None,
                    shared_control: false,
                    ctrl_count: 1,
                    pad_matched: true,
                },
                PromptSlot {
                    ptr: 0,
                    visible: false,
                    prev_pressed: false,
                    armed_release: false,
                    last_text: String::new(),
                    last_pad_bind: None,
                    shared_control: false,
                    ctrl_count: 1,
                    pad_matched: true,
                },
                PromptSlot {
                    ptr: 0,
                    visible: false,
                    prev_pressed: false,
                    armed_release: false,
                    last_text: String::new(),
                    last_pad_bind: None,
                    shared_control: false,
                    ctrl_count: 1,
                    pad_matched: true,
                },
                PromptSlot {
                    ptr: 0,
                    visible: false,
                    prev_pressed: false,
                    armed_release: false,
                    last_text: String::new(),
                    last_pad_bind: None,
                    shared_control: false,
                    ctrl_count: 1,
                    pad_matched: true,
                },
                PromptSlot {
                    ptr: 0,
                    visible: false,
                    prev_pressed: false,
                    armed_release: false,
                    last_text: String::new(),
                    last_pad_bind: None,
                    shared_control: false,
                    ctrl_count: 1,
                    pad_matched: true,
                },
                PromptSlot {
                    ptr: 0,
                    visible: false,
                    prev_pressed: false,
                    armed_release: false,
                    last_text: String::new(),
                    last_pad_bind: None,
                    shared_control: false,
                    ctrl_count: 1,
                    pad_matched: true,
                },
                PromptSlot {
                    ptr: 0,
                    visible: false,
                    prev_pressed: false,
                    armed_release: false,
                    last_text: String::new(),
                    last_pad_bind: None,
                    shared_control: false,
                    ctrl_count: 1,
                    pad_matched: true,
                },
            ],
        }
    }
}

static PROMPTS: Mutex<PromptManager> = Mutex::new(PromptManager::new());
static READY: AtomicBool = AtomicBool::new(false);

fn verify_prompt_prologues(base: usize) -> bool {
    let checks: &[(&str, usize, &[u8])] = &[
        ("RAGE_ALLOC", RVA_RAGE_ALLOC, ENTRY_RAGE_ALLOC),
        ("UIPROMPT_PARAMS_CTOR", RVA_UIPROMPT_PARAMS_CTOR, ENTRY_UIPROMPT_PARAMS_CTOR),
        ("UIPROMPT_CTOR", RVA_UIPROMPT_CTOR, ENTRY_UIPROMPT_CTOR),
        ("UIPROMPT_SET_FLAG", RVA_UIPROMPT_SET_FLAG, ENTRY_UIPROMPT_SET_FLAG),
        ("UIPROMPT_SET_ENABLED", RVA_UIPROMPT_SET_ENABLED, ENTRY_UIPROMPT_SET_ENABLED),
        ("UIPROMPT_SET_ID", RVA_UIPROMPT_SET_ID, ENTRY_UIPROMPT_SET_ID),
        ("UIPROMPT_ADD_CONTROL", RVA_UIPROMPT_ADD_CONTROL, ENTRY_UIPROMPT_ADD_CONTROL),
        ("UIPROMPT_SET_STD_MODE", RVA_UIPROMPT_SET_STD_MODE, ENTRY_UIPROMPT_SET_STD_MODE),
        ("UIPROMPT_SET_TEXT_CSTR", RVA_UIPROMPT_SET_TEXT_CSTR, ENTRY_UIPROMPT_SET_TEXT_CSTR),
        ("UIPROMPT_AFTER_SET_TEXT", RVA_UIPROMPT_AFTER_SET_TEXT, ENTRY_UIPROMPT_AFTER_SET_TEXT),
        ("UIPROMPT_REGISTER", RVA_UIPROMPT_REGISTER, ENTRY_UIPROMPT_REGISTER),
        ("CONTROL_HASH_TO_INPUT", RVA_CONTROL_HASH_TO_INPUT, ENTRY_CONTROL_HASH_TO_INPUT),
    ];
    let mut ok = true;
    for &(name, rva, expected) in checks {
        if !check_bytes(base + rva, expected) {
            tracing::error!("intimacy::prompt: prologue mismatch at {name} (+{rva:#x})");
            ok = false;
        }
    }
    ok
}

fn get_prompt_system(base: usize) -> Option<usize> {
    let sys = unsafe { rd::<usize>(base + RVA_PROMPT_SYSTEM_PTR)? };
    if !is_valid_ptr(sys) {
        return None;
    }
    let active = unsafe { rd::<u8>(sys + 0xE8)? };
    (active == 1).then_some(sys)
}

unsafe fn resolve_control_input(base: usize, candidates: &[(&'static str, u32)]) -> Option<(&'static str, u16, u8)> {
    let lookup: unsafe extern "win64" fn(usize, *mut [u8; 4], u32) =
        unsafe { std::mem::transmute(base + RVA_CONTROL_HASH_TO_INPUT) };
    let map_ptr = base + RVA_CONTROL_HASH_MAP;
    for &(name, hash) in candidates {
        let mut out = [0u8; 4];
        unsafe { lookup(map_ptr, &mut out, hash) };
        let input_id = u16::from_le_bytes([out[0], out[1]]);
        let input_flag = out[2];
        if input_id != 0 && input_flag != 0 {
            return Some((name, input_id, input_flag));
        }
    }
    None
}

unsafe fn set_prompt_flag(base: usize, prompt: usize, flag_idx: u32, val: bool) {
    let f: unsafe extern "win64" fn(usize, u32, u8) =
        unsafe { std::mem::transmute(base + RVA_UIPROMPT_SET_FLAG) };
    unsafe { f(prompt, flag_idx, u8::from(val)) };
}

unsafe fn set_prompt_enabled(base: usize, prompt: usize, enabled: bool) {
    let f: unsafe extern "win64" fn(usize, u8) =
        unsafe { std::mem::transmute(base + RVA_UIPROMPT_SET_ENABLED) };
    unsafe { f(prompt, u8::from(enabled)) };
}

unsafe fn set_prompt_text_cstr(base: usize, prompt: usize, text: &str) {
    let Ok(cs) = CString::new(text.replace('\0', "")) else { return };
    let set_cstr: unsafe extern "win64" fn(usize, *const i8) -> u8 =
        unsafe { std::mem::transmute(base + RVA_UIPROMPT_SET_TEXT_CSTR) };
    let after: unsafe extern "win64" fn(usize, usize) =
        unsafe { std::mem::transmute(base + RVA_UIPROMPT_AFTER_SET_TEXT) };
    let changed = unsafe { set_cstr(prompt + UIPROMPT_TEXT_OFF, cs.as_ptr()) };
    if changed != 0 {
        unsafe {
            let dirty = (prompt + UIPROMPT_DIRTY_OFF) as *mut u8;
            *dirty |= 2;
        }
    }
    unsafe { after(prompt, 0) };
}

unsafe fn create_and_register_slot(
    base: usize,
    sys: usize,
    unique_id: u64,
    candidates: &[(&'static str, u32)],
    initial_label: &str,
    explicit_sort_order: Option<i32>,
) -> usize {
    let Some((ctrl_name, input_id, input_flag)) = (unsafe { resolve_control_input(base, candidates) }) else {
        tracing::warn!("intimacy::prompt: failed to resolve control input for slot {unique_id:#x}");
        return 0;
    };

    let rage_alloc: unsafe extern "win64" fn(usize) -> usize =
        unsafe { std::mem::transmute(base + RVA_RAGE_ALLOC) };
    let prompt = unsafe { rage_alloc(UIPROMPT_SIZE) };
    if !is_valid_ptr(prompt) {
        tracing::error!("intimacy::prompt: RAGE alloc(0xD00) failed for slot {unique_id:#x}");
        return 0;
    }

    let mut params = AlignedPromptParams { bytes: [0u8; 0xC0] };
    let params_ctor: unsafe extern "win64" fn(*mut AlignedPromptParams) -> *mut AlignedPromptParams =
        unsafe { std::mem::transmute(base + RVA_UIPROMPT_PARAMS_CTOR) };
    let prompt_ctor: unsafe extern "win64" fn(usize, *const AlignedPromptParams) -> usize =
        unsafe { std::mem::transmute(base + RVA_UIPROMPT_CTOR) };
    let set_id: unsafe extern "win64" fn(usize, u64) =
        unsafe { std::mem::transmute(base + RVA_UIPROMPT_SET_ID) };
    let set_std_mode: unsafe extern "win64" fn(usize) =
        unsafe { std::mem::transmute(base + RVA_UIPROMPT_SET_STD_MODE) };
    let add_ctrl: unsafe extern "win64" fn(usize, u16, u8) -> u32 =
        unsafe { std::mem::transmute(base + RVA_UIPROMPT_ADD_CONTROL) };
    let register: unsafe extern "win64" fn(usize, usize) =
        unsafe { std::mem::transmute(base + RVA_UIPROMPT_REGISTER) };

    unsafe {
        params_ctor(&mut params);
        prompt_ctor(prompt, &params);
        set_prompt_flag(base, prompt, FLAG_VISIBLE, false);
        set_prompt_flag(base, prompt, FLAG_SCRIPT, true);
        set_prompt_flag(base, prompt, FLAG_IGNORE_DISABLED_CONTROL, true);
        set_id(prompt, unique_id);
        set_std_mode(prompt);
        let ctrl_idx = add_ctrl(prompt, input_id, input_flag);
        if let Some(order) = explicit_sort_order {
            std::ptr::write_volatile((prompt + UIPROMPT_EXPLICIT_ORDER_OFF) as *mut i32, order);
            std::ptr::write_volatile((prompt + UIPROMPT_USE_EXPLICIT_ORDER_OFF) as *mut u8, 1);
            std::ptr::write_volatile((prompt + UIPROMPT_SORT_ORDER_CACHE_OFF) as *mut i32, SORT_ORDER_UNSET);
        }
        set_prompt_text_cstr(base, prompt, initial_label);
        set_prompt_enabled(base, prompt, false);
        register(sys, prompt);

        tracing::info!(
            "intimacy::prompt: registered native CUiPrompt slot {unique_id:#x} @ {prompt:#x} ctrl={ctrl_name} (id={input_id:#x}, flag={input_flag:#x}, idx={ctrl_idx}, order={explicit_sort_order:?})"
        );
    }

    prompt
}

fn ensure_initialized(mgr: &mut PromptManager, base: usize) -> bool {
    if mgr.init_attempted {
        return mgr.prologues_ok && mgr.slots[0].ptr != 0;
    }
    let Some(sys) = get_prompt_system(base) else {
        return false;
    };
    mgr.init_attempted = true;
    mgr.prologues_ok = verify_prompt_prologues(base);
    if !mgr.prologues_ok {
        return false;
    }

    unsafe {
        mgr.slots[0].ptr = create_and_register_slot(
            base,
            sys,
            PROMPT_ID_SPEND_TIME,
            PRIMARY_Y_HASHES,
            "Spend Time With Mandy",
            Some(0),
        );
        mgr.slots[1].ptr = create_and_register_slot(
            base,
            sys,
            PROMPT_ID_SEND_HOME,
            SECONDARY_X_HASHES,
            "Send Mandy Home",
            Some(1),
        );
        mgr.slots[2].ptr = create_and_register_slot(
            base,
            sys,
            PROMPT_ID_PHONE_BOOK,
            PHONE_ACCEPT_HASHES,
            "Text to Book",
            None,
        );
        mgr.slots[3].ptr = create_and_register_slot(
            base,
            sys,
            PROMPT_ID_FURNITURE,
            PRIMARY_Y_HASHES,
            "Use Bed with Mandy",
            None,
        );
        mgr.slots[4].ptr = create_and_register_slot(
            base,
            sys,
            PROMPT_ID_CAR_PRIMARY,
            SECONDARY_X_HASHES,
            "Use Front Seat with Mandy",
            None,
        );
        mgr.slots[5].ptr = create_and_register_slot(
            base,
            sys,
            PROMPT_ID_CAR_SECONDARY,
            CAR_SECONDARY_B_HASHES,
            "Use Backseat with Mandy",
            None,
        );
        mgr.slots[6].ptr = create_and_register_slot(
            base,
            sys,
            PROMPT_ID_ESCORT_PRIMARY,
            PRIMARY_Y_HASHES,
            "Dance on Pole",
            Some(0),
        );
        mgr.slots[7].ptr = create_and_register_slot(
            base,
            sys,
            PROMPT_ID_ESCORT_SECONDARY,
            SECONDARY_X_HASHES,
            "Strip / Restore Outfit",
            Some(1),
        );
        mgr.slots[8].ptr = create_and_register_slot(
            base,
            sys,
            PROMPT_ID_ESCORT_CANCEL,
            CAR_SECONDARY_B_HASHES,
            "Stop Dancing",
            Some(2),
        );
    }

    let ok = mgr.slots[0].ptr != 0;
    READY.store(ok, Ordering::Release);
    ok
}

fn apply_slot(base: usize, slot: &mut PromptSlot, text: Option<&str>) {
    if slot.ptr == 0 {
        return;
    }
    match text {
        Some(lbl) if !lbl.is_empty() => {
            if slot.last_text != lbl {
                unsafe { set_prompt_text_cstr(base, slot.ptr, lbl) };
                slot.last_text.clear();
                slot.last_text.push_str(lbl);
            }
            if !slot.visible {
                unsafe {
                    set_prompt_flag(base, slot.ptr, FLAG_VISIBLE, true);
                    set_prompt_enabled(base, slot.ptr, true);
                }
                slot.visible = true;
                slot.prev_pressed = false;
                slot.armed_release = false;
            }
        }
        _ => {
            if slot.visible {
                unsafe {
                    set_prompt_enabled(base, slot.ptr, false);
                    set_prompt_flag(base, slot.ptr, FLAG_VISIBLE, false);
                }
                slot.visible = false;
                slot.prev_pressed = false;
                slot.armed_release = false;
            }
        }
    }
}

#[inline]
fn step_slot_latch(prev_pressed: &mut bool, armed_release: &mut bool, down: bool) -> bool {
    if !*armed_release {
        if !down {
            *armed_release = true;
        }
        *prev_pressed = down;
        return false;
    }
    let edge = down && !*prev_pressed;
    *prev_pressed = down;
    edge
}

fn pad_btn_input_candidates(btn: u32) -> &'static [&'static str] {
    match btn {
        gamepad::BTN_A => &["INPUT_CONTEXT_A", "INPUT_FRONTEND_ACCEPT", "INPUT_SPRINT"],
        gamepad::BTN_B => &["INPUT_CONTEXT_B", "INPUT_FRONTEND_CANCEL", "INPUT_MELEE_ATTACK_LIGHT"],
        gamepad::BTN_X => &["INPUT_CONTEXT_X", "INPUT_FRONTEND_X", "INPUT_JUMP", "INPUT_RELOAD"],
        gamepad::BTN_Y => &["INPUT_CONTEXT_Y", "INPUT_FRONTEND_Y", "INPUT_ENTER", "INPUT_PICKUP"],
        gamepad::BTN_LB => &["INPUT_FRONTEND_LB", "INPUT_OPEN_WHEEL_MENU", "INPUT_GAME_MENU_TAB_LEFT"],
        gamepad::BTN_RB => &["INPUT_FRONTEND_RB", "INPUT_COVER", "INPUT_GAME_MENU_TAB_RIGHT"],
        gamepad::BTN_LT => &["INPUT_CONTEXT_LT", "INPUT_FRONTEND_LT", "INPUT_AIM"],
        gamepad::BTN_RT => &["INPUT_CONTEXT_RT", "INPUT_FRONTEND_RT", "INPUT_ATTACK"],
        gamepad::BTN_LTHUMB => &["INPUT_FRONTEND_LS", "INPUT_DUCK", "INPUT_SPECIAL_ABILITY"],
        gamepad::BTN_RTHUMB => &["INPUT_FRONTEND_RS", "INPUT_LOOK_BEHIND", "INPUT_SPECIAL_ABILITY_SECONDARY"],
        gamepad::BTN_DPAD_UP => &["INPUT_FRONTEND_UP", "INPUT_PHONE"],
        gamepad::BTN_DPAD_DOWN => &["INPUT_FRONTEND_DOWN", "INPUT_HUD_SPECIAL"],
        gamepad::BTN_DPAD_LEFT => &["INPUT_FRONTEND_LEFT", "INPUT_SELECT_QUICKSELECT_SIDEARMS_LEFT"],
        gamepad::BTN_DPAD_RIGHT => &["INPUT_FRONTEND_RIGHT", "INPUT_SELECT_QUICKSELECT_SIDEARMS_RIGHT"],
        gamepad::BTN_START => &["INPUT_FRONTEND_PAUSE", "INPUT_FRONTEND_PAUSE_ALTERNATE"],
        gamepad::BTN_BACK => &["INPUT_FRONTEND_SELECT", "INPUT_NEXT_CAMERA"],
        _ => &[],
    }
}

unsafe fn resolve_control_by_names(base: usize, names: &[&'static str]) -> Option<(&'static str, u16, u8)> {
    let lookup: unsafe extern "win64" fn(usize, *mut [u8; 4], u32) =
        unsafe { std::mem::transmute(base + RVA_CONTROL_HASH_TO_INPUT) };
    let map_ptr = base + RVA_CONTROL_HASH_MAP;
    for &name in names {
        let hash = joaat(name);
        let mut out = [0u8; 4];
        unsafe { lookup(map_ptr, &mut out, hash) };
        let input_id = u16::from_le_bytes([out[0], out[1]]);
        let input_flag = out[2];
        if input_id != 0 && input_flag != 0 {
            return Some((name, input_id, input_flag));
        }
    }
    None
}

/// Live-updates `CUiPrompt::m_controls` (`[prompt + 0x30..0x44]`) to match the player's
/// full native `PadBind` (or restores the default `INPUT_CONTEXT_Y`/`X` when `PadBind::NONE`),
/// configures GTA 6's native 2-slot bucket coexistence (`FLAG_ALLOW_CONCURRENT_MODES` bit 13 +
/// `[prompt + 0xC7A] = 1`/`2`) whenever both crib prompts share a physical button, refreshes
/// explicit HUD sort order, and marks `[prompt + 0xC7C] |= 0x02` so `CPromptSystem::BeginFrame`
/// rebuilds control buckets cleanly.
unsafe fn sync_slot_controls(
    base: usize,
    slot: &mut PromptSlot,
    slot_idx: usize,
    pad_bind: PadBind,
    allow_shared: bool,
) {
    if slot.ptr == 0 || (slot.last_pad_bind == Some(pad_bind) && slot.shared_control == allow_shared) {
        return;
    }
    let default_cands = if slot_idx == 0 { PRIMARY_Y_HASHES } else { SECONDARY_X_HASHES };
    let mut resolved: Vec<(&'static str, u16, u8)> = Vec::new();
    let mut matched = true;

    if pad_bind == PadBind::NONE {
        if let Some(c) = unsafe { resolve_control_input(base, default_cands) } {
            resolved.push(c);
        }
    } else {
        if pad_bind.modifier != 0 {
            if let Some(c) = unsafe { resolve_control_by_names(base, pad_btn_input_candidates(pad_bind.modifier)) } {
                resolved.push(c);
            } else {
                matched = false;
            }
        }
        if let Some(c) = unsafe { resolve_control_by_names(base, pad_btn_input_candidates(pad_bind.button)) } {
            resolved.push(c);
        } else {
            matched = false;
        }
        if resolved.is_empty() {
            matched = false;
            if let Some(c) = unsafe { resolve_control_input(base, default_cands) } {
                resolved.push(c);
            }
        }
    }

    if resolved.is_empty() {
        return;
    }

    let slot_mask = control_slot_mask(slot_idx, allow_shared);
    unsafe {
        if slot_mask != 0 {
            std::ptr::write_volatile((slot.ptr + UIPROMPT_CONTROL_SLOT_MASK_OFF) as *mut u16, slot_mask);
            set_prompt_flag(base, slot.ptr, FLAG_ALLOW_CONCURRENT_MODES, true);
        } else {
            set_prompt_flag(base, slot.ptr, FLAG_ALLOW_CONCURRENT_MODES, false);
            std::ptr::write_volatile((slot.ptr + UIPROMPT_CONTROL_SLOT_MASK_OFF) as *mut u16, 0);
        }

        let base_entries = (slot.ptr + UIPROMPT_CONTROLS_OFF) as *mut u8;
        std::ptr::write_bytes(base_entries, 0, 16);
        for (i, &(_, id, flag)) in resolved.iter().take(4).enumerate() {
            let entry = base_entries.add(i * 4);
            std::ptr::write_unaligned(entry as *mut u16, id);
            *entry.add(2) = flag;
            *entry.add(3) = 0;
        }
        let count_ptr = (slot.ptr + UIPROMPT_CONTROL_COUNT_OFF) as *mut i32;
        std::ptr::write_volatile(count_ptr, resolved.len().min(4) as i32);

        // Invalidate cached `sort_order` so `FillHudData` (`0x14047E55C`) recomputes from explicit `0xC00`.
        std::ptr::write_volatile((slot.ptr + UIPROMPT_SORT_ORDER_CACHE_OFF) as *mut i32, SORT_ORDER_UNSET);

        // Trigger `CPromptSystem::BeginFrame` (`0x14097C340` -> `0x1456E1B90`) to rebuild control buckets.
        let rt_flags = (slot.ptr + UIPROMPT_RUNTIME_FLAGS_OFF) as *mut u8;
        let prev_rt = std::ptr::read_volatile(rt_flags);
        std::ptr::write_volatile(rt_flags, prev_rt | UIPROMPT_RUNTIME_FLAG_DIRTY_BUCKETS);

        if let Some(mode) = rd::<usize>(slot.ptr + UIPROMPT_MODE_OFF)
            && is_valid_ptr(mode)
        {
            std::ptr::write_volatile((mode + STD_MODE_PRESSED_BITS_OFF) as *mut u16, 0);
            std::ptr::write_volatile((mode + STD_MODE_PROGRESS_OFF) as *mut f32, 0.0);
        }

        let dirty = (slot.ptr + UIPROMPT_DIRTY_OFF) as *mut u8;
        *dirty |= 2;
        let after: unsafe extern "win64" fn(usize, usize) =
            std::mem::transmute(base + RVA_UIPROMPT_AFTER_SET_TEXT);
        after(slot.ptr, 0);
        if slot.visible {
            set_prompt_enabled(base, slot.ptr, false);
            set_prompt_flag(base, slot.ptr, FLAG_VISIBLE, false);
            slot.visible = false;
        }
    }

    let names: Vec<&str> = resolved.iter().map(|(n, _, _)| *n).collect();
    tracing::info!(
        "intimacy::prompt: slot {slot_idx} controls -> [{}] (bind={}, matched={matched}, concurrent_f13={}, slot_mask={slot_mask:#x})",
        names.join(" + "),
        pad_bind.format_ini(),
        slot_mask != 0
    );
    slot.last_pad_bind = Some(pad_bind);
    slot.shared_control = allow_shared;
    slot.ctrl_count = resolved.len().min(4) as u8;
    slot.pad_matched = matched;
    slot.prev_pressed = false;
    slot.armed_release = false;
}

#[inline]
fn eval_slot_down(ctrl_count: u8, bits: u8, progress: f32, kb_active: bool) -> bool {
    if ctrl_count >= 2 {
        if kb_active {
            // Physical keyboard key active with default Game Prompt (`spend_time = None`):
            // GTA 6 maps control[1] (e.g. `INPUT_CONTEXT_Y` -> `F`, `INPUT_CONTEXT_X` -> `Space`).
            let action_bit: u8 = 1u8 << (ctrl_count - 1);
            (bits & action_bit) != 0
        } else {
            // Controller / idle: require ALL bound controls simultaneously (e.g. `LB + Y` => bits & 0x3 == 0x3)
            // so a bare `Y`/`X` press or 1-frame release lag (`bits = 0x2, progress = 0.00`) NEVER fires.
            let req_mask: u8 = (1u8 << ctrl_count) - 1;
            (bits & req_mask) == req_mask
        }
    } else {
        (bits & 1) != 0 || progress > 0.5
    }
}

fn poll_slot_triggered(slot: &mut PromptSlot, label: &str, kb_active: bool) -> bool {
    if !slot.visible || !is_valid_ptr(slot.ptr) {
        slot.prev_pressed = false;
        slot.armed_release = false;
        return false;
    }
    let Some(mode) = (unsafe { rd::<usize>(slot.ptr + UIPROMPT_MODE_OFF) }) else {
        return false;
    };
    if !is_valid_ptr(mode) {
        return false;
    }
    let bits = unsafe { rd::<u8>(mode + STD_MODE_PRESSED_BITS_OFF) }.unwrap_or(0);
    let progress = unsafe { rd::<f32>(mode + STD_MODE_PROGRESS_OFF) }.unwrap_or(0.0);
    let down = eval_slot_down(slot.ctrl_count, bits, progress, kb_active);
    let triggered = step_slot_latch(&mut slot.prev_pressed, &mut slot.armed_release, down);
    if triggered {
        let log_lbl = if slot.last_text.is_empty() { label } else { slot.last_text.as_str() };
        tracing::info!(
            "intimacy::prompt: native CUiPrompt '{log_lbl}' triggered (slot={:#x}, mode={mode:#x}, bits={bits:#x}, progress={progress:.2}, kb_active={kb_active})",
            slot.ptr
        );
    }
    triggered
}

/// True when `slot_idx` (`0` = Spend Time, `1` = Send Home) successfully applied the player's
/// rebound controller `PadBind` onto GTA 6's native `CUiPrompt::m_controls`.
pub fn slot_pad_matched(slot_idx: usize) -> bool {
    if !READY.load(Ordering::Acquire) || slot_idx >= 2 {
        return false;
    }
    PROMPTS.try_lock().map(|m| m.slots[slot_idx].pad_matched).unwrap_or(false)
}

/// Polls GTA 6's native `CStandardPromptMode` input state for both registered crib prompts.
/// `kb_active` must be true ONLY when a physical keyboard key (not a controller button or its
/// release-lag frame) is actively driving input.
/// Returns `(primary_triggered, secondary_triggered)` on a clean rising edge after release.
pub fn poll_triggered(kb_active: bool) -> (bool, bool) {
    if !READY.load(Ordering::Acquire) {
        return (false, false);
    }
    let Ok(mut mgr) = PROMPTS.try_lock() else {
        return (false, false);
    };
    let primary = poll_slot_triggered(&mut mgr.slots[0], "Spend Time With Mandy", kb_active);
    let secondary = poll_slot_triggered(&mut mgr.slots[1], "Send Mandy Home", kb_active);
    (primary, secondary)
}

/// Polls GTA 6's native `CStandardPromptMode` for the Fappages phone booking prompt (`slot[2]`).
pub fn poll_phone_book_triggered() -> bool {
    if !READY.load(Ordering::Acquire) {
        return false;
    }
    let Ok(mut mgr) = PROMPTS.try_lock() else {
        return false;
    };
    poll_slot_triggered(&mut mgr.slots[2], "Text to Book", false)
}

/// Clears trigger latch on the Fappages phone booking prompt (`slot[2]`).
pub fn reset_phone_book_latch() {
    if !READY.load(Ordering::Acquire) {
        return;
    }
    if let Ok(mut mgr) = PROMPTS.try_lock() {
        mgr.slots[2].prev_pressed = false;
        mgr.slots[2].armed_release = false;
    }
}

/// Shows or hides the Fappages phone booking `CUiPrompt` (`slot[2]`, bound to `INPUT_CELLPHONE_SELECT`).
/// Must be called on the script thread under `RVA_NATIVES_LOCK`.
pub fn set_phone_book_prompt(label: Option<&str>) {
    let base = BASE.load(Ordering::Acquire);
    if base == 0 {
        return;
    }
    let Ok(mut mgr) = PROMPTS.try_lock() else {
        return;
    };
    if label.is_none() {
        if !READY.load(Ordering::Acquire) {
            return;
        }
    } else if !ensure_initialized(&mut mgr, base) {
        return;
    }
    apply_slot(base, &mut mgr.slots[2], label);
}

/// Clears trigger edge latches while prompts are inactive/occluded so stale presses never fire later.
pub fn reset_trigger_latches() {
    if !READY.load(Ordering::Acquire) {
        return;
    }
    if let Ok(mut mgr) = PROMPTS.try_lock() {
        for slot in &mut mgr.slots[..2] {
            slot.prev_pressed = false;
            slot.armed_release = false;
        }
    }
}

/// Polls GTA 6's native `CStandardPromptMode` for the context-specific furniture/wall/car prompts:
/// - On-foot furniture/wall (`slot[3]`, `[Y / E]`)
/// - Parked car primary (`slot[4]`, `[X / G]`: Front Seat / Car Hood / Car Trunk / Car Side)
/// - Parked car secondary (`slot[5]`, `[B]`: Backseat)
pub fn poll_furniture_triggered() -> (bool, bool) {
    if !READY.load(Ordering::Acquire) {
        return (false, false);
    }
    let Ok(mut mgr) = PROMPTS.try_lock() else {
        return (false, false);
    };
    let primary = poll_slot_triggered(&mut mgr.slots[3], "Use Furniture", false)
        || poll_slot_triggered(&mut mgr.slots[4], "Use Car", false);
    let secondary = poll_slot_triggered(&mut mgr.slots[5], "Use Backseat", false);
    (primary, secondary)
}

/// Clears trigger latches on all context-specific furniture/wall/car prompts (`slot[3..6]`).
pub fn reset_furniture_latch() {
    if !READY.load(Ordering::Acquire) {
        return;
    }
    if let Ok(mut mgr) = PROMPTS.try_lock() {
        for slot in &mut mgr.slots[3..6] {
            slot.prev_pressed = false;
            slot.armed_release = false;
        }
    }
}

/// Shows or hides context-specific furniture/wall/car `CUiPrompt` slots:
/// - `is_car == false`: shows `slot[3]` (`[Y / E]`) for Bed/Couch/Chair/Table/Counter/Wall.
/// - `is_car == true`: shows `slot[4]` (`[X / G]`) + optional `slot[5]` (`[B]`) so `[Y]` ALWAYS
///   enters/exits vehicles cleanly with zero conflict.
/// Temporarily hides base crib prompts (`slot[0]` & `slot[1]`) while shown.
/// Must be called on the script thread under `RVA_NATIVES_LOCK`.
pub fn set_furniture_prompts(primary: Option<&str>, secondary: Option<&str>, is_car: bool) {
    let base = BASE.load(Ordering::Acquire);
    if base == 0 {
        return;
    }
    let Ok(mut mgr) = PROMPTS.try_lock() else {
        return;
    };
    if primary.is_none() && secondary.is_none() {
        if !mgr.init_attempted {
            return;
        }
        apply_slot(base, &mut mgr.slots[3], None);
        apply_slot(base, &mut mgr.slots[4], None);
        apply_slot(base, &mut mgr.slots[5], None);
        return;
    }
    if !ensure_initialized(&mut mgr, base) {
        return;
    }
    // Temporarily hide base standing prompts while a real furniture/wall/car prompt is active.
    apply_slot(base, &mut mgr.slots[0], None);
    apply_slot(base, &mut mgr.slots[1], None);
    if is_car {
        apply_slot(base, &mut mgr.slots[3], None);
        apply_slot(base, &mut mgr.slots[4], primary);
        apply_slot(base, &mut mgr.slots[5], secondary);
    } else {
        apply_slot(base, &mut mgr.slots[4], None);
        apply_slot(base, &mut mgr.slots[5], None);
        apply_slot(base, &mut mgr.slots[3], primary);
    }
}

/// Updates GTA 6's native bottom-right `CUiPrompt` slots (must be called on the script thread under `RVA_NATIVES_LOCK`),
/// dynamically syncing each slot's native button glyphs (`[prompt + 0x30]`) to the player's rebound `PadBind`
/// and hiding any active furniture/wall/car slots (`slot[3..6]`).
pub fn set_prompts_with_binds(
    primary: Option<&str>,
    primary_pad: PadBind,
    secondary: Option<&str>,
    secondary_pad: PadBind,
) {
    let base = BASE.load(Ordering::Acquire);
    if base == 0 {
        return;
    }
    let Ok(mut mgr) = PROMPTS.try_lock() else { return };
    if primary.is_none() && secondary.is_none() {
        if !mgr.init_attempted {
            return;
        }
    } else if !ensure_initialized(&mut mgr, base) {
        return;
    }
    apply_slot(base, &mut mgr.slots[3], None);
    apply_slot(base, &mut mgr.slots[4], None);
    apply_slot(base, &mut mgr.slots[5], None);
    let allow_shared = primary.is_some()
        && secondary.is_some()
        && slots_share_physical_button(primary_pad, secondary_pad);
    if primary.is_some() {
        unsafe { sync_slot_controls(base, &mut mgr.slots[0], 0, primary_pad, allow_shared) };
    }
    if secondary.is_some() {
        unsafe { sync_slot_controls(base, &mut mgr.slots[1], 1, secondary_pad, allow_shared) };
    }
    apply_slot(base, &mut mgr.slots[0], primary);
    apply_slot(base, &mut mgr.slots[1], secondary);
}

/// Immediately hides all crib & furniture native bottom-right `CUiPrompt` slots (leaving Fappages `slot[2]` untouched).
pub fn hide_all() {
    set_prompts_with_binds(None, PadBind::NONE, None, PadBind::NONE);
}

/// Shows or hides native bottom-right `CUiPrompt` slots for Lucia's Pole Dance, Street Twerk,
/// and Street Escort loops (`slot[6]` `[Y/E]`, `slot[7]` `[X/G]`, `slot[8]` `[B]`).
/// Must be called on the script thread under `RVA_NATIVES_LOCK`.
pub fn set_escort_prompts(primary: Option<&str>, secondary: Option<&str>, cancel: Option<&str>) {
    let base = BASE.load(Ordering::Acquire);
    if base == 0 {
        return;
    }
    let Ok(mut mgr) = PROMPTS.try_lock() else {
        return;
    };
    if primary.is_none() && secondary.is_none() && cancel.is_none() {
        if !mgr.init_attempted {
            return;
        }
        apply_slot(base, &mut mgr.slots[6], None);
        apply_slot(base, &mut mgr.slots[7], None);
        apply_slot(base, &mut mgr.slots[8], None);
        return;
    }
    if !ensure_initialized(&mut mgr, base) {
        return;
    }
    apply_slot(base, &mut mgr.slots[6], primary);
    apply_slot(base, &mut mgr.slots[7], secondary);
    apply_slot(base, &mut mgr.slots[8], cancel);
}

/// Polls GTA 6's native `CStandardPromptMode` for the Escort / Dance prompts (`slot[6..9]`):
/// returns `(primary_y, secondary_x, cancel_b)`.
pub fn poll_escort_triggered() -> (bool, bool, bool) {
    if !READY.load(Ordering::Acquire) {
        return (false, false, false);
    }
    let Ok(mut mgr) = PROMPTS.try_lock() else {
        return (false, false, false);
    };
    let p = poll_slot_triggered(&mut mgr.slots[6], "Escort Primary", false);
    let s = poll_slot_triggered(&mut mgr.slots[7], "Escort Secondary", false);
    let c = poll_slot_triggered(&mut mgr.slots[8], "Escort Cancel", false);
    (p, s, c)
}

/// Clears trigger latches on all Escort / Dance prompt slots (`slot[6..9]`).
pub fn reset_escort_latches() {
    if !READY.load(Ordering::Acquire) {
        return;
    }
    if let Ok(mut mgr) = PROMPTS.try_lock() {
        for slot in &mut mgr.slots[6..9] {
            slot.prev_pressed = false;
            slot.armed_release = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prompt_params_is_16_byte_aligned() {
        assert_eq!(std::mem::align_of::<AlignedPromptParams>(), 16);
        assert!(std::mem::size_of::<AlignedPromptParams>() >= 0xB4);
    }

    #[test]
    fn prompt_ids_are_disjoint_from_burglary() {
        assert_ne!(PROMPT_ID_SPEND_TIME, PROMPT_ID_SEND_HOME);
        assert_ne!(PROMPT_ID_SPEND_TIME, PROMPT_ID_PHONE_BOOK);
        assert_ne!(PROMPT_ID_SEND_HOME, PROMPT_ID_PHONE_BOOK);
        assert_ne!(PROMPT_ID_FURNITURE, PROMPT_ID_SPEND_TIME);
        assert_ne!(PROMPT_ID_FURNITURE, PROMPT_ID_SEND_HOME);
        assert_ne!(PROMPT_ID_FURNITURE, PROMPT_ID_PHONE_BOOK);
        assert_ne!(PROMPT_ID_CAR_PRIMARY, PROMPT_ID_FURNITURE);
        assert_ne!(PROMPT_ID_CAR_PRIMARY, PROMPT_ID_SPEND_TIME);
        assert_ne!(PROMPT_ID_CAR_PRIMARY, PROMPT_ID_SEND_HOME);
        assert_ne!(PROMPT_ID_CAR_SECONDARY, PROMPT_ID_CAR_PRIMARY);
        assert_ne!(PROMPT_ID_CAR_SECONDARY, PROMPT_ID_FURNITURE);
        assert!(PROMPT_ID_SPEND_TIME > 0xBEBE_5000);
        assert!(PROMPT_ID_SEND_HOME > 0xBEBE_5000);
        assert!(PROMPT_ID_PHONE_BOOK > 0xBEBE_5000);
        assert!(PROMPT_ID_FURNITURE > 0xBEBE_5000);
        assert!(PROMPT_ID_CAR_PRIMARY > 0xBEBE_5000);
        assert!(PROMPT_ID_CAR_SECONDARY > 0xBEBE_5000);
    }

    #[test]
    fn prompt_latch_requires_release_before_firing_rising_edge() {
        let mut prev = false;
        let mut armed = false;
        // Button already held when prompt first appears (e.g. exiting car with F/Y) -> must not fire.
        assert!(!step_slot_latch(&mut prev, &mut armed, true));
        assert!(!armed);
        assert!(!step_slot_latch(&mut prev, &mut armed, true));
        // Release arms the latch.
        assert!(!step_slot_latch(&mut prev, &mut armed, false));
        assert!(armed);
        // Next fresh press fires once, held frame does not re-fire.
        assert!(step_slot_latch(&mut prev, &mut armed, true));
        assert!(!step_slot_latch(&mut prev, &mut armed, true));
        assert!(!step_slot_latch(&mut prev, &mut armed, false));
        assert!(step_slot_latch(&mut prev, &mut armed, true));
    }

    #[test]
    fn combo_slot_blocks_bare_y_release_lag_and_allows_kb_default() {
        // Exact live regression from `bbc-mods.log` line 385: `LB+Y` bound (`ctrl_count=2`),
        // controller tapped bare `Y` and released (`bits=0x2, progress=0.00, kb_active=false`).
        assert!(!eval_slot_down(2, 0x02, 0.0, false));
        // Bare `LB` alone (`bits=0x01`) must also never fire on controller.
        assert!(!eval_slot_down(2, 0x01, 0.0, false));
        // Full `LB+Y` combo (`bits=0x03` / `0x33`) fires cleanly on controller.
        assert!(eval_slot_down(2, 0x03, 1.0, false));
        assert!(eval_slot_down(2, 0x33, 1.0, false));
        // Default keyboard `F` / `Space` (`bits=0x02`, physical KB key active) still fires cleanly.
        assert!(eval_slot_down(2, 0x02, 0.0, true));
        // Single-control prompt (`ctrl_count=1`) fires on bit 0 or progress > 0.5.
        assert!(eval_slot_down(1, 0x01, 0.0, false));
        assert!(!eval_slot_down(1, 0x02, 0.0, false));
    }

    #[test]
    fn shared_physical_button_detection_enables_native_concurrent_slots_when_needed() {
        use gamepad::{BTN_LB, BTN_LT, BTN_RB, BTN_X, BTN_Y};

        // Disjoint pairs keep standard exclusive bucket behavior (slot mask = 0).
        assert!(!slots_share_physical_button(PadBind::NONE, PadBind::NONE));
        assert!(!slots_share_physical_button(PadBind::single(BTN_Y), PadBind::combo(BTN_LT, BTN_X)));
        assert!(!slots_share_physical_button(PadBind::combo(BTN_LB, BTN_Y), PadBind::combo(BTN_RB, BTN_X)));
        assert!(!slots_share_physical_button(PadBind::combo(BTN_LB, BTN_Y), PadBind::NONE));
        assert_eq!(control_slot_mask(0, false), 0);
        assert_eq!(control_slot_mask(1, false), 0);

        // Shared-modifier and shared-action pairs assign distinct native `0xC7A` slot masks (`1` & `2`).
        assert!(slots_share_physical_button(PadBind::combo(BTN_LB, BTN_Y), PadBind::combo(BTN_LB, BTN_X)));
        assert!(slots_share_physical_button(PadBind::combo(BTN_LT, BTN_Y), PadBind::combo(BTN_LT, BTN_X)));
        assert!(slots_share_physical_button(PadBind::combo(BTN_LT, BTN_Y), PadBind::single(BTN_Y)));
        assert!(slots_share_physical_button(PadBind::single(BTN_Y), PadBind::combo(BTN_LT, BTN_Y)));
        assert!(slots_share_physical_button(PadBind::combo(BTN_LB, BTN_Y), PadBind::combo(BTN_RB, BTN_Y)));
        assert!(slots_share_physical_button(PadBind::single(BTN_Y), PadBind::single(BTN_Y)));
        assert_eq!(control_slot_mask(0, true), 1);
        assert_eq!(control_slot_mask(1, true), 2);
        assert_eq!(control_slot_mask(2, true), 0);
    }
}
