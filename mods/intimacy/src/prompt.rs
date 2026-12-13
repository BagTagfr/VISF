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

const UIPROMPT_SIZE: usize = 0xD00;
const UIPROMPT_TEXT_OFF: usize = 0xB50;
const UIPROMPT_DIRTY_OFF: usize = 0x124;
/// `CUiPrompt::m_mode` (`CStandardPromptMode*`), stored by `CUiPrompt::SetMode` (`0x14050AD72`).
const UIPROMPT_MODE_OFF: usize = 0xC40;
/// `CStandardPromptMode::m_controlBits` (`u8`, bit 0 = control 0 pressed in `CControl`, set by `0x14042D744`).
const STD_MODE_PRESSED_BITS_OFF: usize = 0x10;
/// `CStandardPromptMode::m_progress` (`f32`, set to `1.0` on press by `0x14042D5B2`).
const STD_MODE_PROGRESS_OFF: usize = 0x14;
const FLAG_VISIBLE: u32 = 0;
const FLAG_SCRIPT: u32 = 1;
const FLAG_IGNORE_DISABLED_CONTROL: u32 = 61;

#[repr(C, align(16))]
struct AlignedPromptParams {
    bytes: [u8; 0xC0],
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
}

struct PromptManager {
    init_attempted: bool,
    prologues_ok: bool,
    slots: [PromptSlot; 6],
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
                },
                PromptSlot {
                    ptr: 0,
                    visible: false,
                    prev_pressed: false,
                    armed_release: false,
                    last_text: String::new(),
                },
                PromptSlot {
                    ptr: 0,
                    visible: false,
                    prev_pressed: false,
                    armed_release: false,
                    last_text: String::new(),
                },
                PromptSlot {
                    ptr: 0,
                    visible: false,
                    prev_pressed: false,
                    armed_release: false,
                    last_text: String::new(),
                },
                PromptSlot {
                    ptr: 0,
                    visible: false,
                    prev_pressed: false,
                    armed_release: false,
                    last_text: String::new(),
                },
                PromptSlot {
                    ptr: 0,
                    visible: false,
                    prev_pressed: false,
                    armed_release: false,
                    last_text: String::new(),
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
        set_prompt_text_cstr(base, prompt, initial_label);
        set_prompt_enabled(base, prompt, false);
        register(sys, prompt);

        tracing::info!(
            "intimacy::prompt: registered native CUiPrompt slot {unique_id:#x} @ {prompt:#x} ctrl={ctrl_name} (id={input_id:#x}, flag={input_flag:#x}, idx={ctrl_idx})"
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
        );
        mgr.slots[1].ptr = create_and_register_slot(
            base,
            sys,
            PROMPT_ID_SEND_HOME,
            SECONDARY_X_HASHES,
            "Send Mandy Home",
        );
        mgr.slots[2].ptr = create_and_register_slot(
            base,
            sys,
            PROMPT_ID_PHONE_BOOK,
            PHONE_ACCEPT_HASHES,
            "Text to Book",
        );
        mgr.slots[3].ptr = create_and_register_slot(
            base,
            sys,
            PROMPT_ID_FURNITURE,
            PRIMARY_Y_HASHES,
            "Use Bed with Mandy",
        );
        mgr.slots[4].ptr = create_and_register_slot(
            base,
            sys,
            PROMPT_ID_CAR_PRIMARY,
            SECONDARY_X_HASHES,
            "Use Front Seat with Mandy",
        );
        mgr.slots[5].ptr = create_and_register_slot(
            base,
            sys,
            PROMPT_ID_CAR_SECONDARY,
            CAR_SECONDARY_B_HASHES,
            "Use Backseat with Mandy",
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

fn poll_slot_triggered(slot: &mut PromptSlot, label: &str) -> bool {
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
    let down = (bits & 1) != 0 || progress > 0.5;
    let triggered = step_slot_latch(&mut slot.prev_pressed, &mut slot.armed_release, down);
    if triggered {
        let log_lbl = if slot.last_text.is_empty() { label } else { slot.last_text.as_str() };
        tracing::info!(
            "intimacy::prompt: native CUiPrompt '{log_lbl}' triggered (slot={:#x}, mode={mode:#x}, bits={bits:#x}, progress={progress:.2})",
            slot.ptr
        );
    }
    triggered
}

/// Polls GTA 6's native `CStandardPromptMode` input state for both registered crib prompts.
/// Returns `(primary_triggered, secondary_triggered)` on a clean rising edge after release.
pub fn poll_triggered() -> (bool, bool) {
    if !READY.load(Ordering::Acquire) {
        return (false, false);
    }
    let Ok(mut mgr) = PROMPTS.try_lock() else {
        return (false, false);
    };
    let primary = poll_slot_triggered(&mut mgr.slots[0], "Spend Time With Mandy");
    let secondary = poll_slot_triggered(&mut mgr.slots[1], "Send Mandy Home");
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
    poll_slot_triggered(&mut mgr.slots[2], "Text to Book")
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
    let primary = poll_slot_triggered(&mut mgr.slots[3], "Use Furniture")
        || poll_slot_triggered(&mut mgr.slots[4], "Use Car");
    let secondary = poll_slot_triggered(&mut mgr.slots[5], "Use Backseat");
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

/// Updates GTA 6's native bottom-right `CUiPrompt` slots (must be called on the script thread under `RVA_NATIVES_LOCK`):
/// - `primary`: `[Y / E]` ("Spend Time With Mandy")
/// - `secondary`: `[X / G]` ("Send Mandy Home")
/// Also ensures any context-specific furniture/wall/car prompts (`slot[3..6]`) are hidden when base prompts are active.
pub fn set_prompts(primary: Option<&str>, secondary: Option<&str>) {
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
    apply_slot(base, &mut mgr.slots[0], primary);
    apply_slot(base, &mut mgr.slots[1], secondary);
}

/// Immediately hides all crib & furniture native bottom-right `CUiPrompt` slots.
pub fn hide_all() {
    set_prompts(None, None);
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
}
