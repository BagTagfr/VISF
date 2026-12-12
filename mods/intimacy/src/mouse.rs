//! Standalone Win32 Raw Input mouse & scroll-wheel listener on a hidden `HWND_MESSAGE` thread.
//!
//! Receives raw relative hardware mouse deltas (`lLastX`, `lLastY`) and scroll-wheel detents
//! (`RI_MOUSE_WHEEL`) without touching `apps/larp`'s window procedure, so orbit camera mouse look
//! and wheel zoom work smoothly whether the game locks/re-centers the cursor or leaves it free.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};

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

#[repr(C)]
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
    fn GetRawInputData(
        h_raw_input: isize,
        ui_command: u32,
        p_data: *mut c_void,
        pcb_size: *mut u32,
        cb_size_header: u32,
    ) -> u32;
}

static STARTED: AtomicBool = AtomicBool::new(false);
static CAPTURE_ACTIVE: AtomicBool = AtomicBool::new(false);
static ACCUM_DX: AtomicI32 = AtomicI32::new(0);
static ACCUM_DY: AtomicI32 = AtomicI32::new(0);
static ACCUM_WHEEL: AtomicI32 = AtomicI32::new(0);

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

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_INPUT && CAPTURE_ACTIVE.load(Ordering::Relaxed) {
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
        if ret != u32::MAX && pkt.header.dw_type == RIM_TYPEMOUSE {
            let m = &pkt.mouse;
            if (m.us_flags & MOUSE_MOVE_ABSOLUTE) == 0 {
                if m.l_last_x != 0 {
                    ACCUM_DX.fetch_add(m.l_last_x, Ordering::Relaxed);
                }
                if m.l_last_y != 0 {
                    ACCUM_DY.fetch_add(m.l_last_y, Ordering::Relaxed);
                }
            }
            if (m.us_button_flags & RI_MOUSE_WHEEL) != 0 && m.us_button_data != 0 {
                ACCUM_WHEEL.fetch_add(i32::from(m.us_button_data), Ordering::Relaxed);
            }
        }
        return 0;
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// Spawns the lightweight background Win32 Raw Input listener thread once.
pub fn start() {
    if STARTED.swap(true, Ordering::AcqRel) {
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
