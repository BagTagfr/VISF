//! Universal, LARP-version-independent `xinput1_4.dll` proxy & mod loader.
//!
//! Drop `xinput1_4.dll` and `bbc_mods.dll` into ANY unmodified stock LARP `bin\` folder
//! (v1.2.2, v1.2.3, v1.2.4, v1.2.5+, NVIDIA or AMD):
//! 1. All XInput calls are transparently forwarded to `<System32>\xinput1_4.dll` (resolved
//!    lazily outside the loader lock via `GetSystemDirectoryW`).
//! 2. Patches ONLY the host `larp.exe`'s IAT slot for `LoadLibraryExW` so when `larp.exe`
//!    maps `game_scarlett_master.exe` (build 1.0.2.1):
//!    - Captures `title_base` and reads `title_tls_index` from the PE TLS directory BEFORE
//!      `larp_loader::tls::redirect` zeroes `AddressOfIndex`.
//!    - Places a one-shot 14-byte jump at GTA 6's `mainCRTStartup` (`base + 0x056A_1EC8`).
//! 3. At the exact moment `larp.exe` finishes ALL of its own setup (`tls::redirect`,
//!    `bind_imports`, `recording_threads`, `bvh_builder`, `dlss`, `mapmouse`, `vehicle`,
//!    `prompts`) and invokes `base + 0x056A_1EC8`:
//!    - Restores the original 14 bytes of `base + 0x056A_1EC8`.
//!    - Loads `bin\bbc_mods.dll` (beside this proxy) and any `<larp_root>\mods\*.dll`,
//!      calling `bbc_mod_init(base: usize, tls_index: u32)` on each before the title executes
//!      its first instruction.

use std::ffi::c_void;
use std::fs::OpenOptions;
use std::io::Write;
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use std::sync::Once;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

use windows_sys::Win32::Foundation::{ERROR_DEVICE_NOT_CONNECTED, HMODULE};
use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
use windows_sys::Win32::System::LibraryLoader::{
    DisableThreadLibraryCalls, GetModuleFileNameW, GetModuleHandleW, GetProcAddress, LoadLibraryW,
};
use windows_sys::Win32::System::Memory::{PAGE_EXECUTE_READWRITE, PAGE_READWRITE, VirtualProtect};
use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;

// GTA 6 build 1.0.2.1 (`game_scarlett_master.exe`) verified constants.
const TITLE_ENTRY_RVA: usize = 0x056A_1EC8;
const TITLE_ENTRY_BYTES: [u8; 14] = [
    0x48, 0x83, 0xEC, 0x28, // sub rsp, 0x28
    0xE8, 0x0B, 0x00, 0x00, 0x00, // call __security_init_cookie
    0x48, 0x83, 0xC4, 0x28, // add rsp, 0x28
    0xE9, // jmp __scrt_common_main_seh (rel32 follows)
];
/// `RVA_TEXT_LOOKUP` (`bbc_mods::pause_entries`): if already starts with `0xE9`, a legacy
/// compiled-in modded `larp.exe` already installed mods — skip to avoid double-hooking.
const RVA_TEXT_LOOKUP: usize = 0x0375_D280;
const MIN_TITLE_IMAGE_SIZE: u32 = 0x0A00_0000;

static SELF_MODULE: AtomicUsize = AtomicUsize::new(0);
static ORIG_LOAD_LIBRARY_EX_W: AtomicUsize = AtomicUsize::new(0);
static TITLE_BASE: AtomicUsize = AtomicUsize::new(0);
static TITLE_TLS_INDEX: AtomicU32 = AtomicU32::new(u32::MAX);
static ENTRY_INSTALLED: AtomicBool = AtomicBool::new(false);
static MODS_LOADED: AtomicBool = AtomicBool::new(false);

// ---------------------------------------------------------------------------------------------
// Logging (`<larp_root>\logs\bbc-loader.log`)

fn self_dir() -> Option<PathBuf> {
    let h = SELF_MODULE.load(Ordering::Acquire) as HMODULE;
    let mut buf = [0u16; 1024];
    let n = unsafe { GetModuleFileNameW(h, buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if n == 0 || n >= buf.len() {
        return None;
    }
    let path = PathBuf::from(String::from_utf16_lossy(&buf[..n]));
    path.parent().map(PathBuf::from)
}

fn larp_root() -> Option<PathBuf> {
    let d = self_dir()?;
    if d.file_name().is_some_and(|n| n.eq_ignore_ascii_case("bin")) {
        d.parent().map(PathBuf::from)
    } else {
        Some(d)
    }
}

fn log_line(msg: &str) {
    let Some(root) = larp_root() else { return };
    let logs = root.join("logs");
    let _ = std::fs::create_dir_all(&logs);
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(logs.join("bbc-loader.log")) {
        let _ = writeln!(f, "[bbc-loader] {msg}");
    }
}

// ---------------------------------------------------------------------------------------------
// Real System32\xinput1_4.dll lazy forwarding (zero loader-lock calls in DllMain)

static INIT_REAL: Once = Once::new();
static REAL_XINPUT_GET_STATE: AtomicUsize = AtomicUsize::new(0);
static REAL_XINPUT_SET_STATE: AtomicUsize = AtomicUsize::new(0);
static REAL_XINPUT_GET_CAPS: AtomicUsize = AtomicUsize::new(0);
static REAL_XINPUT_ENABLE: AtomicUsize = AtomicUsize::new(0);
static REAL_XINPUT_GET_BATT: AtomicUsize = AtomicUsize::new(0);
static REAL_XINPUT_GET_KEY: AtomicUsize = AtomicUsize::new(0);
static REAL_XINPUT_GET_AUDIO: AtomicUsize = AtomicUsize::new(0);
static REAL_ORD_100: AtomicUsize = AtomicUsize::new(0);
static REAL_ORD_101: AtomicUsize = AtomicUsize::new(0);
static REAL_ORD_102: AtomicUsize = AtomicUsize::new(0);
static REAL_ORD_103: AtomicUsize = AtomicUsize::new(0);
static REAL_ORD_104: AtomicUsize = AtomicUsize::new(0);
static REAL_ORD_108: AtomicUsize = AtomicUsize::new(0);
static REAL_ORD_109: AtomicUsize = AtomicUsize::new(0);

fn ensure_real_xinput() {
    INIT_REAL.call_once(|| unsafe {
        let mut sys = [0u16; 512];
        let n = GetSystemDirectoryW(sys.as_mut_ptr(), sys.len() as u32) as usize;
        if n == 0 || n >= sys.len() {
            return;
        }
        let mut path = PathBuf::from(String::from_utf16_lossy(&sys[..n]));
        path.push("xinput1_4.dll");
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        let h = LoadLibraryW(wide.as_ptr());
        if h.is_null() {
            log_line(&format!("failed to load real {}", path.display()));
            return;
        }
        let get_name = |name: &[u8]| -> usize {
            GetProcAddress(h, name.as_ptr()).map_or(0, |f| f as usize)
        };
        let get_ord = |ord: usize| -> usize {
            GetProcAddress(h, ord as *const u8).map_or(0, |f| f as usize)
        };
        REAL_XINPUT_GET_STATE.store(get_name(b"XInputGetState\0"), Ordering::Release);
        REAL_XINPUT_SET_STATE.store(get_name(b"XInputSetState\0"), Ordering::Release);
        REAL_XINPUT_GET_CAPS.store(get_name(b"XInputGetCapabilities\0"), Ordering::Release);
        REAL_XINPUT_ENABLE.store(get_name(b"XInputEnable\0"), Ordering::Release);
        REAL_XINPUT_GET_BATT.store(get_name(b"XInputGetBatteryInformation\0"), Ordering::Release);
        REAL_XINPUT_GET_KEY.store(get_name(b"XInputGetKeystroke\0"), Ordering::Release);
        REAL_XINPUT_GET_AUDIO.store(get_name(b"XInputGetAudioDeviceIds\0"), Ordering::Release);
        REAL_ORD_100.store(get_ord(100), Ordering::Release);
        REAL_ORD_101.store(get_ord(101), Ordering::Release);
        REAL_ORD_102.store(get_ord(102), Ordering::Release);
        REAL_ORD_103.store(get_ord(103), Ordering::Release);
        REAL_ORD_104.store(get_ord(104), Ordering::Release);
        REAL_ORD_108.store(get_ord(108), Ordering::Release);
        REAL_ORD_109.store(get_ord(109), Ordering::Release);
    });
}

macro_rules! fwd5 {
    ($fn_name:ident, $slot:ident) => {
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn $fn_name(
            a1: usize,
            a2: usize,
            a3: usize,
            a4: usize,
            a5: usize,
        ) -> u32 {
            ensure_real_xinput();
            let p = $slot.load(Ordering::Acquire);
            if p == 0 {
                return ERROR_DEVICE_NOT_CONNECTED;
            }
            type Fn5 = unsafe extern "system" fn(usize, usize, usize, usize, usize) -> u32;
            let f: Fn5 = unsafe { std::mem::transmute(p) };
            unsafe { f(a1, a2, a3, a4, a5) }
        }
    };
}

fwd5!(proxy_xinput_get_state, REAL_XINPUT_GET_STATE);
fwd5!(proxy_xinput_set_state, REAL_XINPUT_SET_STATE);
fwd5!(proxy_xinput_get_capabilities, REAL_XINPUT_GET_CAPS);
fwd5!(proxy_xinput_get_battery_information, REAL_XINPUT_GET_BATT);
fwd5!(proxy_xinput_get_keystroke, REAL_XINPUT_GET_KEY);
fwd5!(proxy_xinput_get_audio_device_ids, REAL_XINPUT_GET_AUDIO);
fwd5!(proxy_ord_100, REAL_ORD_100);
fwd5!(proxy_ord_101, REAL_ORD_101);
fwd5!(proxy_ord_102, REAL_ORD_102);
fwd5!(proxy_ord_103, REAL_ORD_103);
fwd5!(proxy_ord_104, REAL_ORD_104);
fwd5!(proxy_ord_108, REAL_ORD_108);
fwd5!(proxy_ord_109, REAL_ORD_109);

#[unsafe(no_mangle)]
pub unsafe extern "system" fn proxy_xinput_enable(enable: i32) {
    ensure_real_xinput();
    let p = REAL_XINPUT_ENABLE.load(Ordering::Acquire);
    if p != 0 {
        type Fn1 = unsafe extern "system" fn(i32);
        let f: Fn1 = unsafe { std::mem::transmute(p) };
        unsafe { f(enable) };
    }
}

// ---------------------------------------------------------------------------------------------
// PE helpers + IAT hook on `larp.exe`'s `LoadLibraryExW`

unsafe fn patch_host_iat_load_library_ex_w() -> bool {
    let base = unsafe { GetModuleHandleW(std::ptr::null()) } as usize;
    if base == 0 {
        return false;
    }
    let dos_magic = unsafe { (base as *const u16).read_unaligned() };
    if dos_magic != 0x5A4D {
        return false;
    }
    let pe_off = unsafe { ((base + 0x3C) as *const u32).read_unaligned() } as usize;
    let pe_sig = unsafe { ((base + pe_off) as *const u32).read_unaligned() };
    if pe_sig != 0x0000_4550 {
        return false;
    }
    // PE32+ optional header: magic at pe_off + 24 (0x20B), DataDirectory[1] (Import) at pe_off + 24 + 120.
    let opt_magic = unsafe { ((base + pe_off + 24) as *const u16).read_unaligned() };
    if opt_magic != 0x020B {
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
                // Only named imports (high bit clear).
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

unsafe fn cstr_eq(mut ptr: *const u8, expected: &[u8]) -> bool {
    for &b in expected {
        if unsafe { *ptr } != b {
            return false;
        }
        ptr = unsafe { ptr.add(1) };
    }
    unsafe { *ptr == 0 }
}

/// Checks if a freshly mapped module is GTA 6 (`game_scarlett_master.exe` build 1.0.2.1).
/// Returns `Some(tls_index)` if matched.
unsafe fn inspect_title_image(base: usize) -> Option<u32> {
    if base < 0x10000 {
        return None;
    }
    if unsafe { (base as *const u16).read_unaligned() } != 0x5A4D {
        return None;
    }
    let pe_off = unsafe { ((base + 0x3C) as *const u32).read_unaligned() } as usize;
    if pe_off > 0x1000 || unsafe { ((base + pe_off) as *const u32).read_unaligned() } != 0x0000_4550 {
        return None;
    }
    let opt_magic = unsafe { ((base + pe_off + 24) as *const u16).read_unaligned() };
    if opt_magic != 0x020B {
        return None;
    }
    let size_of_image = unsafe { ((base + pe_off + 24 + 56) as *const u32).read_unaligned() };
    if size_of_image < MIN_TITLE_IMAGE_SIZE || (TITLE_ENTRY_RVA + 14) > size_of_image as usize {
        return None;
    }
    // Verify exact entry bytes at `TITLE_ENTRY_RVA` (`mainCRTStartup`).
    let entry_slice = unsafe { std::slice::from_raw_parts((base + TITLE_ENTRY_RVA) as *const u8, 14) };
    if entry_slice != TITLE_ENTRY_BYTES {
        return None;
    }
    // Read OS-allocated static TLS index from PE DataDirectory[9] (`AddressOfIndex` at +16)
    // BEFORE `larp_loader::tls::redirect` zeroes it.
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
    stub[0..6].copy_from_slice(&[0xFF, 0x25, 0x00, 0x00, 0x00, 0x00]); // jmp qword ptr [rip+0]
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
                log_line(&format!(
                    "caught title image at {base:#x} (tls_index={tls_idx}); armed one-shot entry hook at {:#x}",
                    base + TITLE_ENTRY_RVA
                ));
            } else {
                log_line(&format!("caught title image at {base:#x} but VirtualProtect failed"));
            }
        }
    }
    h
}

/// Runs on the title's main thread right BEFORE GTA 6's first instruction executes,
/// AFTER stock `larp.exe` has finished 100% of its own hooks, TLS redirect, and import binding.
unsafe extern "system" fn title_entry_trampoline(param: *mut c_void) -> u32 {
    let base = TITLE_BASE.load(Ordering::Acquire);
    let tls_idx = TITLE_TLS_INDEX.load(Ordering::Acquire);
    let entry_addr = base + TITLE_ENTRY_RVA;

    // 1) Restore the exact original 14 bytes of GTA 6's entry point.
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

    // 2) Load `bin\bbc_mods.dll` and any `<larp_root>\mods\*.dll` once.
    if !MODS_LOADED.swap(true, Ordering::AcqRel) {
        // Guard against double-install if user still has a legacy compiled-in modded `larp.exe`.
        let text_b0 = unsafe { ((base + RVA_TEXT_LOOKUP) as *const u8).read_volatile() };
        if text_b0 == 0xE9 {
            log_line("detected legacy compiled-in mods already active on text lookup; skipping DLL mod init to avoid double-hooking");
        } else {
            load_and_init_mod_dlls(base, tls_idx);
        }
    }

    // 3) Hand control cleanly to GTA 6's real entry point!
    type Entry = unsafe extern "system" fn(*mut c_void) -> u32;
    let real_entry: Entry = unsafe { std::mem::transmute(entry_addr) };
    unsafe { real_entry(param) }
}

fn load_and_init_mod_dlls(base: usize, tls_idx: u32) {
    let mut candidates: Vec<PathBuf> = Vec::new();
    let mut seen_names: Vec<String> = Vec::new();
    if let Some(dir) = self_dir() {
        let primary = dir.join("bbc_mods.dll");
        if primary.is_file() {
            candidates.push(primary);
            seen_names.push("bbc_mods.dll".into());
        }
    }
    // Load drop-in plugins from `<larp_root>\mods\*.dll` first (so user overrides win),
    // then bundled official plugins from `<larp_root>\bin\mods\*.dll`.
    let mut plugin_dirs: Vec<PathBuf> = Vec::new();
    if let Some(root) = larp_root() {
        plugin_dirs.push(root.join("mods"));
    }
    if let Some(dir) = self_dir() {
        let bin_mods = dir.join("mods");
        if !plugin_dirs.contains(&bin_mods) {
            plugin_dirs.push(bin_mods);
        }
    }
    for mods_dir in plugin_dirs {
        if let Ok(rd) = std::fs::read_dir(&mods_dir) {
            let mut extra: Vec<PathBuf> = rd
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.is_file() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("dll")))
                .collect();
            extra.sort();
            for p in extra {
                let key = p
                    .file_name()
                    .map(|n| n.to_string_lossy().to_ascii_lowercase())
                    .unwrap_or_default();
                if !key.is_empty() && !seen_names.contains(&key) {
                    seen_names.push(key);
                    candidates.push(p);
                }
            }
        }
    }

    if candidates.is_empty() {
        log_line("no bbc_mods.dll or mods/*.dll found");
        return;
    }

    type InitFn = unsafe extern "C" fn(usize, u32);
    for dll_path in candidates {
        let wide: Vec<u16> = dll_path.as_os_str().encode_wide().chain(Some(0)).collect();
        let h = unsafe { LoadLibraryW(wide.as_ptr()) };
        if h.is_null() {
            log_line(&format!(
                "failed to load {}: {}",
                dll_path.display(),
                std::io::Error::last_os_error()
            ));
            continue;
        }
        if let Some(sym) = unsafe { GetProcAddress(h, b"bbc_mod_init\0".as_ptr()) } {
            let init: InitFn = unsafe { std::mem::transmute(sym) };
            log_line(&format!(
                "initializing {} (base={base:#x}, tls_index={tls_idx})",
                dll_path.display()
            ));
            unsafe { init(base, tls_idx) };
        } else {
            log_line(&format!(
                "loaded {} (no bbc_mod_init export; DllMain-only plugin)",
                dll_path.display()
            ));
        }
    }
}

// ---------------------------------------------------------------------------------------------
// DllMain

/// Exported marker so `bbc_mods.dll` knows `xinput1_4.dll` is actively driving initialization
/// and does not install a duplicate `LoadLibraryExW` IAT hook when VODKA's `mods\` loader
/// pre-loads DLLs from `<vodka_root>\mods\`.
#[unsafe(no_mangle)]
pub extern "C" fn bbc_loader_active() -> u32 {
    1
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

const DLL_PROCESS_ATTACH: u32 = 1;

#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllMain(hinst: HMODULE, reason: u32, _reserved: *mut c_void) -> i32 {
    if reason == DLL_PROCESS_ATTACH {
        SELF_MODULE.store(hinst as usize, Ordering::Release);
        unsafe { DisableThreadLibraryCalls(hinst) };
        // Patch ONLY the game runner's (`larp.exe` / `vodka.exe`) IAT slot for `LoadLibraryExW`
        // (no LoadLibraryW inside DllMain; skip GUI wrappers like `vodka-launcher.exe`).
        if !is_gui_launcher_host() {
            let _ = unsafe { patch_host_iat_load_library_ex_w() };
        }
    }
    1
}
