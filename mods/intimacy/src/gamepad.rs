//! Zero-dependency XInput controller polling via `xinput1_4.dll` (fallback `xinput1_3.dll` / `xinput9_1_0.dll`).
//!
//! Uses `LoadLibraryA` + `GetProcAddress` directly from `kernel32` so no Cargo.lock or import changes are needed.

use std::sync::OnceLock;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct XInputGamepad {
    pub buttons: u16,
    pub left_trigger: u8,
    pub right_trigger: u8,
    pub thumb_lx: i16,
    pub thumb_ly: i16,
    pub thumb_rx: i16,
    pub thumb_ry: i16,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct XInputState {
    packet_number: u32,
    gamepad: XInputGamepad,
}

pub const BTN_DPAD_UP: u16 = 0x0001;
pub const BTN_DPAD_DOWN: u16 = 0x0002;
pub const BTN_DPAD_LEFT: u16 = 0x0004;
pub const BTN_DPAD_RIGHT: u16 = 0x0008;
pub const BTN_LTHUMB: u16 = 0x0040;
pub const BTN_RTHUMB: u16 = 0x0080;
pub const BTN_LB: u16 = 0x0100;
pub const BTN_RB: u16 = 0x0200;
#[allow(dead_code)]
pub const BTN_A: u16 = 0x1000;
pub const BTN_B: u16 = 0x2000;
pub const BTN_X: u16 = 0x4000;
pub const BTN_Y: u16 = 0x8000;

type XInputGetStateFn = unsafe extern "system" fn(u32, *mut XInputState) -> u32;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryA(name: *const u8) -> *mut std::ffi::c_void;
    fn GetProcAddress(module: *mut std::ffi::c_void, proc: *const u8) -> *const std::ffi::c_void;
}

static XINPUT_FN: OnceLock<Option<XInputGetStateFn>> = OnceLock::new();

fn get_fn() -> Option<XInputGetStateFn> {
    *XINPUT_FN.get_or_init(|| {
        for dll in [b"xinput1_4.dll\0".as_slice(), b"xinput1_3.dll\0", b"xinput9_1_0.dll\0"] {
            unsafe {
                let h = LoadLibraryA(dll.as_ptr());
                if !h.is_null() {
                    let p = GetProcAddress(h, b"XInputGetState\0".as_ptr());
                    if !p.is_null() {
                        return Some(std::mem::transmute::<*const std::ffi::c_void, XInputGetStateFn>(p));
                    }
                }
            }
        }
        None
    })
}

pub struct PadState {
    prev_buttons: u16,
    cur: XInputGamepad,
    connected: bool,
}

impl PadState {
    pub const fn new() -> Self {
        Self {
            prev_buttons: 0,
            cur: XInputGamepad {
                buttons: 0,
                left_trigger: 0,
                right_trigger: 0,
                thumb_lx: 0,
                thumb_ly: 0,
                thumb_rx: 0,
                thumb_ry: 0,
            },
            connected: false,
        }
    }

    /// Polls controllers `0..4`, latches the first connected pad, and updates button edge state.
    pub fn poll(&mut self) {
        self.prev_buttons = self.cur.buttons;
        let Some(f) = get_fn() else {
            self.connected = false;
            self.cur = XInputGamepad::default();
            return;
        };
        for idx in 0..4u32 {
            let mut st = XInputState::default();
            let err = unsafe { f(idx, &mut st) };
            if err == 0 {
                self.cur = st.gamepad;
                self.connected = true;
                return;
            }
        }
        self.connected = false;
        self.cur = XInputGamepad::default();
    }

    #[inline]
    pub fn connected(&self) -> bool {
        self.connected
    }

    #[inline]
    pub fn held(&self, mask: u16) -> bool {
        self.connected && (self.cur.buttons & mask) == mask
    }

    /// True on the frame `btn` transitions from up -> down while `modifier` is held.
    #[inline]
    pub fn combo_pressed(&self, modifier: u16, btn: u16) -> bool {
        self.connected
            && (self.cur.buttons & modifier) == modifier
            && (self.cur.buttons & btn) == btn
            && (self.prev_buttons & btn) == 0
    }

    /// True on the frame `btn` transitions from up -> down with neither shoulder modifier (`LB`/`RB`) held.
    #[allow(dead_code)]
    #[inline]
    pub fn pressed(&self, btn: u16) -> bool {
        self.connected
            && (self.cur.buttons & (BTN_LB | BTN_RB)) == 0
            && (self.cur.buttons & btn) == btn
            && (self.prev_buttons & btn) == 0
    }

    /// Normalized Left Stick `(x, y)` in `[-1, 1]` with radial deadzone `0.22`.
    pub fn left_stick(&self) -> (f32, f32) {
        if !self.connected {
            return (0.0, 0.0);
        }
        let mut x = (self.cur.thumb_lx as f32 / 32767.0).clamp(-1.0, 1.0);
        let mut y = (self.cur.thumb_ly as f32 / 32767.0).clamp(-1.0, 1.0);
        if x.abs() < 0.22 {
            x = 0.0;
        }
        if y.abs() < 0.22 {
            y = 0.0;
        }
        (x, y)
    }

    /// Normalized Right Stick `(x, y)` in `[-1, 1]` with radial deadzone `0.22`.
    pub fn right_stick(&self) -> (f32, f32) {
        if !self.connected {
            return (0.0, 0.0);
        }
        let mut x = (self.cur.thumb_rx as f32 / 32767.0).clamp(-1.0, 1.0);
        let mut y = (self.cur.thumb_ry as f32 / 32767.0).clamp(-1.0, 1.0);
        if x.abs() < 0.22 {
            x = 0.0;
        }
        if y.abs() < 0.22 {
            y = 0.0;
        }
        (x, y)
    }

    /// Normalized `(LT, RT)` in `[0, 1]` with trigger deadzone `30/255`.
    pub fn triggers(&self) -> (f32, f32) {
        if !self.connected {
            return (0.0, 0.0);
        }
        let lt = if self.cur.left_trigger > 30 {
            (self.cur.left_trigger - 30) as f32 / 225.0
        } else {
            0.0
        };
        let rt = if self.cur.right_trigger > 30 {
            (self.cur.right_trigger - 30) as f32 / 225.0
        } else {
            0.0
        };
        (lt, rt)
    }
}
