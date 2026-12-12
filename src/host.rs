//! What the host launcher hands to the mods: its inline-detour helper (as in bbc-wardrobe) and
//! a writer for pointer slots in the mapped executable (vtable slots), done here with
//! `VirtualProtect`.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

/// The host's inline detour: patch `target` (whose first bytes must equal `entry`, with
/// `rip_rel` listing RIP-relative instruction offsets inside them) to jump to `hook`, and store a
/// trampoline to the original in `original`.
pub type DetourFn = fn(target: usize, entry: &[u8], rip_rel: &[usize], hook: usize, original: &AtomicUsize) -> Result<(), String>;

static DETOUR: OnceLock<DetourFn> = OnceLock::new();
static TITLE_TLS_INDEX: AtomicU32 = AtomicU32::new(u32::MAX);

/// Stores the host's detour helper (once; later calls keep the first).
pub fn set_detour(detour: DetourFn) {
    let _ = DETOUR.set(detour);
}

/// Stores the mapped title's TLS slot index (provided by `xinput1_4.dll` or `larp-loader`).
pub fn set_title_tls_index(index: u32) {
    TITLE_TLS_INDEX.store(index, Ordering::Release);
}

/// Returns the mapped title's TLS slot index, if provided by the host.
pub fn title_tls_index() -> Option<u32> {
    let idx = TITLE_TLS_INDEX.load(Ordering::Acquire);
    (idx != u32::MAX).then_some(idx)
}

/// Places an inline detour through the host's helper (see `set_detour`).
pub fn detour(target: usize, entry: &[u8], hook: usize, original: &AtomicUsize) -> Result<(), String> {
    detour_rip(target, entry, &[], hook, original)
}

/// Places an inline detour with optional RIP-relative displacement offsets inside `entry`.
pub fn detour_rip(
    target: usize,
    entry: &[u8],
    rip_rel: &[usize],
    hook: usize,
    original: &AtomicUsize,
) -> Result<(), String> {
    match DETOUR.get() {
        Some(d) => d(target, entry, rip_rel, hook, original),
        None => Err("no detour helper was given (bbc_mods::host::set_detour)".to_owned()),
    }
}

/// Reads a pointer-sized slot at `addr`.
///
/// # Safety
/// `addr` must be readable (inside the mapped executable).
pub(crate) unsafe fn read_slot(addr: usize) -> usize {
    unsafe { std::ptr::read_volatile(addr as *const usize) }
}

/// Writes a pointer-sized slot at `addr` (read-only pages are unprotected for the write).
///
/// # Safety
/// `addr` must be a pointer slot inside the mapped executable, written before other threads use it.
pub(crate) unsafe fn write_slot(addr: usize, value: usize) -> Result<(), String> {
    use windows_sys::Win32::System::Memory::{PAGE_PROTECTION_FLAGS, PAGE_READWRITE, VirtualProtect};
    let mut old: PAGE_PROTECTION_FLAGS = 0;
    let size = std::mem::size_of::<usize>();
    if unsafe { VirtualProtect(addr as *const _, size, PAGE_READWRITE, &mut old) } == 0 {
        return Err(format!("VirtualProtect failed at {addr:#x}"));
    }
    unsafe { std::ptr::write_volatile(addr as *mut usize, value) };
    let mut ignored: PAGE_PROTECTION_FLAGS = 0;
    unsafe { VirtualProtect(addr as *const _, size, old, &mut ignored) };
    Ok(())
}
