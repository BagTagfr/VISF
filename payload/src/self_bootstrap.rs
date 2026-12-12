//! Self-bootstrap fallback for native `mods\` loaders (such as VODKA's built-in `mods\` loader)
//! when `bbc_mods.dll` is loaded directly without `xinput1_4.dll`.
//!
//! - If `xinput1_4.dll` is already loaded and exports `bbc_loader_active`, `DllMain` does nothing
//!   and lets `xinput1_4.dll` drive `bbc_mod_init(base, tls_index)` as usual.
//! - Otherwise (e.g., user dropped `bbc_mods.dll` straight into `<vodka_root>\mods\`), `DllMain`
//!   patches the host runner's IAT `LoadLibraryExW` slot (zero `LoadLibraryW` in `DllMain`),
//!   captures `title_base` and `title_tls_index` before `tls::redirect`, arms a one-shot 14-byte
//!   trampoline at GTA 6's `mainCRTStartup`, and runs `bbc_mod_init(base, tls_index)` right before
//!   the title executes its first instruction.

use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

use windows_sys::Win32::Foundation::HMODULE;
use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
use windows_sys::Win32::System::LibraryLoader::{
    DisableThreadLibraryCalls, GetModuleFileNameW, GetModuleHandleW, GetProcAddress, LoadLibraryW,
};
use windows_sys::Win32::System::Memory::{PAGE_EXECUTE_READWRITE, PAGE_READWRITE, VirtualProtect};

const TITLE_ENTRY_RVA: usize = 0x056A_1EC8;
const TITLE_ENTRY_BYTES: [u8; 14] = [
    0x48, 0x83, 0xEC, 0x28,
    0xE8, 0x0B, 0x00, 0x00, 0x00,
    0x48, 0x83, 0xC4, 0x28,
    0xE9,
];
const RVA_TEXT_LOOKUP: usize = 0x0375_D280;
const MIN_TITLE_IMAGE_SIZE: u32 = 0x0A00_0000;

static SELF_MODULE: AtomicUsize = AtomicUsize::new(0);
static ORIG_LOAD_LIBRARY_EX_W: AtomicUsize = AtomicUsize::new(0);
static TITLE_BASE: AtomicUsize = AtomicUsize::new(0);
static TITLE_TLS_INDEX: AtomicU32 = AtomicU32::new(u32::MAX);
static ENTRY_INSTALLED: AtomicBool = AtomicBool::new(false);
static BOOTSTRAPPED: AtomicBool = AtomicBool::new(false);

unsafe fn cstr_eq(mut ptr: *const u8, expected: &[u8]) -> bool {
    for &b in expected {
        if unsafe { *ptr } != b {
            return false;
        }
        ptr = unsafe { ptr.add(1) };
    }
    unsafe { *ptr == 0 }
}

fn is_xinput_loader_active() -> bool {
    const XINPUT_W: &[u16] = &[
        b'x' as u16, b'i' as u16, b'n' as u16, b'p' as u16, b'u' as u16, b't' as u16,
        b'1' as u16, b'_' as u16, b'4' as u16, b'.' as u16, b'd' as u16, b'l' as u16,
        b'l' as u16, 0,
    ];
    let h = unsafe { GetModuleHandleW(XINPUT_W.as_ptr()) };
    if h.is_null() {
        return false;
    }
    unsafe { GetProcAddress(h, b"bbc_loader_active\0".as_ptr()) }.is_some()
}

fn is_gui_launcher_host() -> bool {
    let mut buf = [0u16; 1024];
    let n = unsafe { GetModuleFileNameW(std::ptr::null_mut(), buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if n == 0 || n >= buf.len() {
        return false;
    }
    let path = PathBuf::from(String::from_utf16_lossy(&buf[..n]));
    path.file_name().is_some_and(|name| {
        let low = name.to_string_lossy().to_ascii_lowercase();
        low == "vodka-launcher.exe" || low == "bbc-mod-manager.exe"
    })
}

unsafe fn patch_host_iat_load_library_ex_w() -> bool {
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
                    if unsafe { cstr_eq(name_ptr, b"LoadLibraryExW") } {
                        let slot = iat_p as *mut usize;
                        let orig = unsafe { slot.read() };
                        if orig != 0 && orig != (hook_load_library_ex_w as *const () as usize) {
                            let mut old = 0u32;
                            if unsafe { VirtualProtect(slot.cast(), 8, PAGE_READWRITE, &mut old) } != 0 {
                                ORIG_LOAD_LIBRARY_EX_W.store(orig, Ordering::Release);
                                unsafe { slot.write(hook_load_library_ex_w as *const () as usize) };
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

unsafe fn inspect_title_image(base: usize) -> Option<u32> {
    if base < 0x10000 || unsafe { (base as *const u16).read_unaligned() } != 0x5A4D {
        return None;
    }
    let pe_off = unsafe { ((base + 0x3C) as *const u32).read_unaligned() } as usize;
    if pe_off > 0x1000 || unsafe { ((base + pe_off) as *const u32).read_unaligned() } != 0x0000_4550 {
        return None;
    }
    if unsafe { ((base + pe_off + 24) as *const u16).read_unaligned() } != 0x020B {
        return None;
    }
    let size_of_image = unsafe { ((base + pe_off + 24 + 56) as *const u32).read_unaligned() };
    if size_of_image < MIN_TITLE_IMAGE_SIZE || (TITLE_ENTRY_RVA + 14) > size_of_image as usize {
        return None;
    }
    let entry_slice = unsafe { std::slice::from_raw_parts((base + TITLE_ENTRY_RVA) as *const u8, 14) };
    if entry_slice != TITLE_ENTRY_BYTES {
        return None;
    }
    let tls_dir_rva = unsafe { ((base + pe_off + 24 + 112 + 9 * 8) as *const u32).read_unaligned() } as usize;
    let mut tls_index = u32::MAX;
    if tls_dir_rva != 0 && tls_dir_rva + 24 <= size_of_image as usize {
        let index_ptr = unsafe { ((base + tls_dir_rva + 16) as *const usize).read_unaligned() };
        if index_ptr >= base && index_ptr + 4 <= base + size_of_image as usize {
            tls_index = unsafe { (index_ptr as *const u32).read_unaligned() };
        }
    }
    Some(tls_index)
}

unsafe fn arm_one_shot_entry_hook(base: usize) -> bool {
    let target = (base + TITLE_ENTRY_RVA) as *mut u8;
    let mut old = 0u32;
    if unsafe { VirtualProtect(target.cast(), 14, PAGE_EXECUTE_READWRITE, &mut old) } == 0 {
        return false;
    }
    let mut stub = [0u8; 14];
    stub[0..6].copy_from_slice(&[0xFF, 0x25, 0x00, 0x00, 0x00, 0x00]);
    let dest = title_entry_trampoline as *const () as u64;
    stub[6..14].copy_from_slice(&dest.to_le_bytes());
    unsafe {
        std::ptr::copy_nonoverlapping(stub.as_ptr(), target, 14);
        let mut ign = 0u32;
        VirtualProtect(target.cast(), 14, old, &mut ign);
        FlushInstructionCache((-1isize) as *mut c_void, target.cast(), 14);
    }
    true
}

unsafe extern "system" fn hook_load_library_ex_w(
    lib_name: *const u16,
    file: *mut c_void,
    flags: u32,
) -> HMODULE {
    type Orig = unsafe extern "system" fn(*const u16, *mut c_void, u32) -> HMODULE;
    let orig_ptr = ORIG_LOAD_LIBRARY_EX_W.load(Ordering::Acquire);
    let orig: Orig = unsafe { std::mem::transmute(orig_ptr) };
    let h = unsafe { orig(lib_name, file, flags) };
    if !h.is_null() && !ENTRY_INSTALLED.load(Ordering::Acquire) {
        let base = h as usize;
        if let Some(tls_idx) = unsafe { inspect_title_image(base) } {
            TITLE_BASE.store(base, Ordering::Release);
            TITLE_TLS_INDEX.store(tls_idx, Ordering::Release);
            if unsafe { arm_one_shot_entry_hook(base) } {
                ENTRY_INSTALLED.store(true, Ordering::Release);
            }
        }
    }
    h
}

fn launcher_root() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    if dir.file_name().is_some_and(|n| n.eq_ignore_ascii_case("bin")) {
        dir.parent().map(PathBuf::from).or_else(|| Some(dir.to_path_buf()))
    } else {
        Some(dir.to_path_buf())
    }
}

fn init_sibling_plugins(base: usize, tls_idx: u32) {
    let h = SELF_MODULE.load(Ordering::Acquire) as HMODULE;
    let mut buf = [0u16; 1024];
    let n = unsafe { GetModuleFileNameW(h, buf.as_mut_ptr(), buf.len() as u32) } as usize;
    let self_name = if n > 0 && n < buf.len() {
        PathBuf::from(String::from_utf16_lossy(&buf[..n]))
            .file_name()
            .map(|s| s.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default()
    } else {
        "bbc_mods.dll".to_owned()
    };
    let Some(root) = launcher_root() else { return };
    let mods_dir = root.join("mods");
    let Ok(rd) = std::fs::read_dir(&mods_dir) else { return };
    let mut extra: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("dll"))
                && p.file_name().is_some_and(|f| !f.to_string_lossy().eq_ignore_ascii_case(&self_name))
        })
        .collect();
    extra.sort();
    type InitFn = unsafe extern "C" fn(usize, u32);
    for dll_path in extra {
        let wide: Vec<u16> = dll_path.as_os_str().encode_wide().chain(Some(0)).collect();
        let mod_h = unsafe { LoadLibraryW(wide.as_ptr()) };
        if mod_h.is_null() {
            continue;
        }
        if let Some(sym) = unsafe { GetProcAddress(mod_h, b"bbc_mod_init\0".as_ptr()) } {
            let init: InitFn = unsafe { std::mem::transmute(sym) };
            unsafe { init(base, tls_idx) };
        }
    }
}

unsafe extern "system" fn title_entry_trampoline(param: *mut c_void) -> u32 {
    let base = TITLE_BASE.load(Ordering::Acquire);
    let tls_idx = TITLE_TLS_INDEX.load(Ordering::Acquire);
    let entry_addr = base + TITLE_ENTRY_RVA;

    let target = entry_addr as *mut u8;
    let mut old = 0u32;
    if unsafe { VirtualProtect(target.cast(), 14, PAGE_EXECUTE_READWRITE, &mut old) } != 0 {
        unsafe {
            std::ptr::copy_nonoverlapping(TITLE_ENTRY_BYTES.as_ptr(), target, 14);
            let mut ign = 0u32;
            VirtualProtect(target.cast(), 14, old, &mut ign);
            FlushInstructionCache((-1isize) as *mut c_void, target.cast(), 14);
        }
    }

    if !BOOTSTRAPPED.swap(true, Ordering::AcqRel) {
        let text_b0 = unsafe { ((base + RVA_TEXT_LOOKUP) as *const u8).read_volatile() };
        if text_b0 != 0xE9 {
            crate::bbc_mod_init(base, tls_idx);
            init_sibling_plugins(base, tls_idx);
        }
    }

    type Entry = unsafe extern "system" fn(*mut c_void) -> u32;
    let real_entry: Entry = unsafe { std::mem::transmute(entry_addr) };
    unsafe { real_entry(param) }
}

const DLL_PROCESS_ATTACH: u32 = 1;

#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllMain(hinst: HMODULE, reason: u32, _reserved: *mut c_void) -> i32 {
    if reason == DLL_PROCESS_ATTACH {
        SELF_MODULE.store(hinst as usize, Ordering::Release);
        unsafe { DisableThreadLibraryCalls(hinst) };
        if !is_xinput_loader_active() && !is_gui_launcher_host() {
            let _ = unsafe { patch_host_iat_load_library_ex_w() };
        }
    }
    1
}
