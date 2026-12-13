//! Standalone Win32 Raw Input mouse & scroll-wheel listener on a hidden `HWND_MESSAGE` thread.
//!
//! Receives raw relative hardware mouse deltas (`lLastX`, `lLastY`) and scroll-wheel detents
//! (`RI_MOUSE_WHEEL`) without touching `apps/larp`'s window procedure, so orbit camera mouse look
//! and wheel zoom work smoothly whether the game locks/re-centers the cursor or leaves it free.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicUsize, Ordering};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, HWND_MESSAGE, MSG, RegisterClassW,
    TranslateMessage, WNDCLASSW,
};

const WM_INPUT: u32 = 0x00FF;
const RID_INPUT: u32 = 0x1000_0003;
const RIDEV_INPUTSINK: u32 = 0x0000_0100;
const RIM_TYPEMOUSE: u32 = 0;
const MOUSE_MOVE_ABSOLUTE: u16 = 0x0001;
const RI_MOUSE_WHEEL: u16 = 0x0400;
const PAGE_READWRITE: u32 = 0x04;

#[repr(C)]
#[derive(Clone, Copy)]
struct RawInputDevice {
    us_usage_page: u16,
    us_usage: u16,
    dw_flags: u32,
    hwnd_target: HWND,
}

#[repr(C)]
struct RawInputHeader {
    dw_type: u32,
    dw_size: u32,
    h_device: isize,
    w_param: usize,
}

/// Verified against Windows 10 SDK `WinUser.h` (`tagRAWMOUSE`, x64 ABI).
#[repr(C)]
struct RawMouse {
    us_flags: u16,
    _pad: u16,
    us_button_flags: u16,
    us_button_data: i16,
    ul_raw_buttons: u32,
    l_last_x: i32,
    l_last_y: i32,
    ul_extra_information: u32,
}

#[repr(C)]
struct RawInputMousePacket {
    header: RawInputHeader,
    mouse: RawMouse,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn RegisterRawInputDevices(devices: *const RawInputDevice, num_devices: u32, cb_size: u32) -> i32;
    fn GetRegisteredRawInputDevices(
        devices: *mut RawInputDevice,
        num_devices: *mut u32,
        cb_size: u32,
    ) -> u32;
    fn GetRawInputData(
        h_raw_input: isize,
        ui_command: u32,
        p_data: *mut c_void,
        pcb_size: *mut u32,
        cb_size_header: u32,
    ) -> u32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleW(module_name: *const u16) -> *mut c_void;
    fn VirtualProtect(addr: *const c_void, size: usize, new_protect: u32, old_protect: *mut u32) -> i32;
}

static STARTED: AtomicBool = AtomicBool::new(false);
static CAPTURE_ACTIVE: AtomicBool = AtomicBool::new(false);
static ACCUM_DX: AtomicI32 = AtomicI32::new(0);
static ACCUM_DY: AtomicI32 = AtomicI32::new(0);
static ACCUM_WHEEL: AtomicI32 = AtomicI32::new(0);
/// Always-on scroll wheel accumulator for KB+M `WheelUp` / `WheelDown` keybinds (even outside scenes).
static ACCUM_BIND_WHEEL: AtomicI32 = AtomicI32::new(0);
/// Always-on mouse movement/button activity latch for live KB+M vs Controller prompt icon switching.
static MOUSE_ACTIVE: AtomicBool = AtomicBool::new(false);
static ORIG_GET_RAW_INPUT_DATA: AtomicUsize = AtomicUsize::new(0);

#[inline]
fn record_mouse_packet(pkt: &RawInputMousePacket, orbit_capture: bool) {
    if pkt.header.dw_type != RIM_TYPEMOUSE {
        return;
    }
    let m = &pkt.mouse;
    let wheel = if (m.us_button_flags & RI_MOUSE_WHEEL) != 0 && m.us_button_data != 0 {
        i32::from(m.us_button_data)
    } else {
        0
    };
    if m.l_last_x != 0 || m.l_last_y != 0 || m.us_button_flags != 0 || wheel != 0 {
        MOUSE_ACTIVE.store(true, Ordering::Relaxed);
    }
    if wheel != 0 {
        ACCUM_BIND_WHEEL.fetch_add(wheel, Ordering::Relaxed);
    }
    if !orbit_capture {
        return;
    }
    if (m.us_flags & MOUSE_MOVE_ABSOLUTE) == 0 {
        if m.l_last_x != 0 {
            ACCUM_DX.fetch_add(m.l_last_x, Ordering::Relaxed);
        }
        if m.l_last_y != 0 {
            ACCUM_DY.fetch_add(m.l_last_y, Ordering::Relaxed);
        }
    }
    if wheel != 0 {
        ACCUM_WHEEL.fetch_add(wheel, Ordering::Relaxed);
    }
}

/// Returns true if the host launcher (e.g. VODKA's `vodka-raw-mouse` thread) already registered a
/// raw-input mouse device (`UsagePage=1, Usage=2`). Calling `RegisterRawInputDevices` on our own
/// hidden window in that case would steal raw mouse ownership away from the host's aiming thread.
fn host_owns_raw_mouse() -> bool {
    let mut count: u32 = 0;
    let sz = std::mem::size_of::<RawInputDevice>() as u32;
    let _ = unsafe { GetRegisteredRawInputDevices(std::ptr::null_mut(), &mut count, sz) };
    if count == 0 || count > 64 {
        return false;
    }
    let mut devs = vec![
        RawInputDevice {
            us_usage_page: 0,
            us_usage: 0,
            dw_flags: 0,
            hwnd_target: std::ptr::null_mut(),
        };
        count as usize
    ];
    let got = unsafe { GetRegisteredRawInputDevices(devs.as_mut_ptr(), &mut count, sz) };
    if got == u32::MAX {
        return false;
    }
    devs[..(got as usize).min(devs.len())]
        .iter()
        .any(|d| d.us_usage_page == 0x01 && d.us_usage == 0x02)
}

unsafe fn cstr_eq(mut ptr: *const u8, expected: &[u8]) -> bool {
    for &b in expected {
        if unsafe { *ptr } != b {
            return false;
        }
        ptr = unsafe { ptr.add(1) };
    }
    unsafe { *ptr == 0 }
}

/// Non-invasive read-only IAT tap on the host runner's `user32!GetRawInputData` slot.
/// Lets VISF orbit camera read raw mouse deltas when `CAPTURE_ACTIVE` is true without ever calling
/// `RegisterRawInputDevices` or disturbing VODKA's dedicated raw-input aiming thread.
unsafe fn patch_host_iat_get_raw_input_data() -> bool {
    let base = unsafe { GetModuleHandleW(std::ptr::null()) } as usize;
    if base == 0 || unsafe { (base as *const u16).read_unaligned() } != 0x5A4D {
        return false;
    }
    let pe_off = unsafe { ((base + 0x3C) as *const u32).read_unaligned() } as usize;
    if unsafe { ((base + pe_off) as *const u32).read_unaligned() } != 0x0000_4550 {
        return false;
    }
    if unsafe { ((base + pe_off + 24) as *const u16).read_unaligned() } != 0x020B {
        return false;
    }
    let imp_rva = unsafe { ((base + pe_off + 24 + 120) as *const u32).read_unaligned() } as usize;
    if imp_rva == 0 {
        return false;
    }

    let mut desc = base + imp_rva;
    let mut patched = false;
    loop {
        let orig_ft = unsafe { (desc as *const u32).read_unaligned() } as usize;
        let name_rva = unsafe { ((desc + 12) as *const u32).read_unaligned() } as usize;
        let ft = unsafe { ((desc + 16) as *const u32).read_unaligned() } as usize;
        if name_rva == 0 && ft == 0 {
            break;
        }
        if ft != 0 && orig_ft != 0 {
            let mut oft_p = base + orig_ft;
            let mut iat_p = base + ft;
            loop {
                let thunk = unsafe { (oft_p as *const u64).read_unaligned() };
                if thunk == 0 {
                    break;
                }
                if (thunk & (1u64 << 63)) == 0 {
                    let name_ptr = (base + thunk as usize + 2) as *const u8;
                    if unsafe { cstr_eq(name_ptr, b"GetRawInputData") } {
                        let slot = iat_p as *mut usize;
                        let orig = unsafe { slot.read() };
                        if orig != 0 && orig != (hook_get_raw_input_data as *const () as usize) {
                            let mut old = 0u32;
                            if unsafe { VirtualProtect(slot.cast(), 8, PAGE_READWRITE, &mut old) } != 0 {
                                ORIG_GET_RAW_INPUT_DATA.store(orig, Ordering::Release);
                                unsafe { slot.write(hook_get_raw_input_data as *const () as usize) };
                                let mut ign = 0u32;
                                unsafe { VirtualProtect(slot.cast(), 8, old, &mut ign) };
                                patched = true;
                            }
                        }
                    }
                }
                oft_p += 8;
                iat_p += 8;
            }
        }
        desc += 20;
    }
    patched
}

unsafe extern "system" fn hook_get_raw_input_data(
    h_raw_input: isize,
    ui_command: u32,
    p_data: *mut c_void,
    pcb_size: *mut u32,
    cb_size_header: u32,
) -> u32 {
    type Orig = unsafe extern "system" fn(isize, u32, *mut c_void, *mut u32, u32) -> u32;
    let orig_ptr = ORIG_GET_RAW_INPUT_DATA.load(Ordering::Acquire);
    let orig: Orig = unsafe { std::mem::transmute(orig_ptr) };
    let ret = unsafe { orig(h_raw_input, ui_command, p_data, pcb_size, cb_size_header) };
    if ret != u32::MAX
        && ui_command == RID_INPUT
        && !p_data.is_null()
        && (ret as usize) >= std::mem::size_of::<RawInputMousePacket>()
    {
        let pkt = unsafe { (p_data as *const RawInputMousePacket).read_unaligned() };
        record_mouse_packet(&pkt, CAPTURE_ACTIVE.load(Ordering::Relaxed));
    }
    ret
}

/// Enables or disables accumulating raw mouse deltas (clears any queued deltas when turned off).
pub fn set_capture(on: bool) {
    let prev = CAPTURE_ACTIVE.swap(on, Ordering::Relaxed);
    if !on || !prev {
        ACCUM_DX.store(0, Ordering::Relaxed);
        ACCUM_DY.store(0, Ordering::Relaxed);
        ACCUM_WHEEL.store(0, Ordering::Relaxed);
    }
}

/// Drains accumulated `(dx, dy, wheel_notches_120)` since the previous frame.
pub fn take_deltas() -> (i32, i32, i32) {
    let dx = ACCUM_DX.swap(0, Ordering::Relaxed);
    let dy = ACCUM_DY.swap(0, Ordering::Relaxed);
    let wh = ACCUM_WHEEL.swap(0, Ordering::Relaxed);
    (dx, dy, wh)
}

/// Drains raw scroll-wheel detents for `WheelUp` / `WheelDown` keybinds (call once per frame).
pub fn take_bind_wheel() -> i32 {
    ACCUM_BIND_WHEEL.swap(0, Ordering::Relaxed)
}

/// Returns true once if any raw mouse movement, click, or scroll occurred since last poll.
pub fn take_mouse_activity() -> bool {
    MOUSE_ACTIVE.swap(false, Ordering::Relaxed)
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_INPUT {
        let mut pkt: RawInputMousePacket = unsafe { std::mem::zeroed() };
        let mut sz = std::mem::size_of::<RawInputMousePacket>() as u32;
        let hdr_sz = std::mem::size_of::<RawInputHeader>() as u32;
        let ret = unsafe {
            GetRawInputData(
                lparam,
                RID_INPUT,
                (&mut pkt as *mut RawInputMousePacket).cast::<c_void>(),
                &mut sz,
                hdr_sz,
            )
        };
        if ret != u32::MAX {
            record_mouse_packet(&pkt, CAPTURE_ACTIVE.load(Ordering::Relaxed));
        }
        return 0;
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// Starts raw mouse delta capture for scene orbit camera:
/// - If the host launcher (e.g. VODKA) already owns Windows raw mouse input, taps its
///   `GetRawInputData` IAT slot read-only so we never steal raw mouse ownership from host aiming.
/// - Otherwise spawns the standalone `HWND_MESSAGE` raw-input listener thread as before.
pub fn start() {
    if STARTED.swap(true, Ordering::AcqRel) {
        return;
    }
    if host_owns_raw_mouse() && unsafe { patch_host_iat_get_raw_input_data() } {
        tracing::info!("intimacy: sharing host raw mouse input via GetRawInputData IAT tap");
        return;
    }
    let _ = std::thread::Builder::new().name("intimacy-mouse".into()).spawn(|| unsafe {
        let class_name: Vec<u16> = "IntimacyRawMouseSink\0".encode_utf16().collect();
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.lpfnWndProc = Some(wnd_proc);
        wc.lpszClassName = class_name.as_ptr();
        RegisterClassW(&wc);

        let hwnd = CreateWindowExW(
            0,
            class_name.as_ptr(),
            std::ptr::null(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        );
        if hwnd.is_null() {
            tracing::warn!("intimacy: CreateWindowExW(HWND_MESSAGE) failed for raw mouse input");
            return;
        }
        let dev = RawInputDevice {
            us_usage_page: 0x01, // HID_USAGE_PAGE_GENERIC
            us_usage: 0x02,      // HID_USAGE_GENERIC_MOUSE
            dw_flags: RIDEV_INPUTSINK,
            hwnd_target: hwnd,
        };
        let ok = RegisterRawInputDevices(&dev, 1, std::mem::size_of::<RawInputDevice>() as u32);
        if ok == 0 {
            tracing::warn!("intimacy: RegisterRawInputDevices(mouse) failed");
            return;
        }
        tracing::info!("intimacy: raw mouse orbit & scroll-wheel listener active");

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_input_abi_sizes_match_win64() {
        assert_eq!(std::mem::size_of::<RawInputHeader>(), 24);
        assert_eq!(std::mem::size_of::<RawMouse>(), 24);
        assert_eq!(std::mem::size_of::<RawInputMousePacket>(), 48);
    }
}
