//! Self-contained x86-64 inline detour & title TLS index provider for standalone `bbc_mods.dll`.
//!
//! Mirrors `larp-loader::detour` + `larp-loader::title_tls_index` with zero dependency on the
//! LARP binary or workspace so `bbc_mods.dll` runs on any stock upstream LARP release.

use std::ffi::c_void;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEM_RESERVE, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE, PAGE_READWRITE,
    VirtualAlloc, VirtualProtect,
};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

const JUMP: [u8; 6] = [0xFF, 0x25, 0, 0, 0, 0];
const JUMP_LEN: usize = JUMP.len() + 8;
const MAX_DISPLACED: usize = 19;
const SLOT: usize = (JUMP_LEN + MAX_DISPLACED + JUMP_LEN).next_multiple_of(16);
const PAGE: usize = 0x1000;
const REACH: usize = 0x6000_0000;

struct InstalledDetour {
    target: usize,
    orig_bytes: Vec<u8>,
    relay: usize,
    current_hook: usize,
}

static PAGES: Mutex<Vec<(usize, usize)>> = Mutex::new(Vec::new());
static DETOURS: Mutex<Vec<InstalledDetour>> = Mutex::new(Vec::new());

fn alloc_near(target: usize) -> Result<usize, String> {
    const GRANULE: usize = 0x1_0000;
    let above = target.next_multiple_of(GRANULE);
    for k in 0..(1usize << 14) {
        for hint in [
            target.checked_sub(GRANULE + k * GRANULE),
            Some(above + k * GRANULE),
        ] {
            let Some(hint) = hint else { continue };
            let p = unsafe {
                VirtualAlloc(
                    hint as *const c_void,
                    PAGE,
                    MEM_COMMIT | MEM_RESERVE,
                    PAGE_READWRITE,
                )
            };
            if !p.is_null() {
                return Ok(p as usize);
            }
        }
    }
    Err(format!("no free executable page near {target:#x}"))
}

/// Places a 5-byte `jmp rel32` detour at `target`, verifying `displaced` bytes first and
/// adjusting any RIP-relative 32-bit displacements listed in `rip_relative`.
///
/// # Safety
/// Same contract as `larp_loader::detour`: called before the title starts executing.
pub unsafe fn detour(
    target: usize,
    displaced: &[u8],
    rip_relative: &[usize],
    hook: usize,
    original: &AtomicUsize,
) -> Result<(), String> {
    let len = displaced.len();
    if !(5..=MAX_DISPLACED).contains(&len) {
        return Err(format!("invalid detour length {len}"));
    }
    if let Some(&at) = rip_relative.iter().find(|&&at| at + 4 > len) {
        return Err(format!("rip_relative offset {at} out of bounds"));
    }

    // Support chaining multiple mods / plugins on the same target address: if another mod already
    // detoured `target` with matching original bytes, redirect the existing relay's jump target
    // (`relay + 6`) to the new `hook` and hand the previous hook back in `original`.
    let mut detours = DETOURS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(existing) = detours.iter_mut().find(|d| d.target == target) {
        let min_len = existing.orig_bytes.len().min(len);
        if existing.orig_bytes[..min_len] != displaced[..min_len] {
            return Err(format!("chained detour bytes differ at {target:#x}"));
        }
        let prev_hook = existing.current_hook;
        let ptr_addr = existing.relay + JUMP.len();
        unsafe {
            let mut old = 0u32;
            if VirtualProtect(ptr_addr as *const _, 8, PAGE_EXECUTE_READWRITE, &mut old) == 0 {
                return Err(format!("VirtualProtect(chain relay {ptr_addr:#x}) failed"));
            }
            std::ptr::copy_nonoverlapping((hook as u64).to_le_bytes().as_ptr(), ptr_addr as *mut u8, 8);
            VirtualProtect(ptr_addr as *const _, 8, old, &mut old);
            FlushInstructionCache(GetCurrentProcess(), existing.relay as *const _, JUMP_LEN);
        }
        existing.current_hook = hook;
        original.store(prev_hook, Ordering::Release);
        return Ok(());
    }

    if unsafe { std::slice::from_raw_parts(target as *const u8, len) } != displaced {
        return Err(format!("entry bytes differ at {target:#x}"));
    }

    let mut pages = PAGES.lock().unwrap_or_else(|e| e.into_inner());
    let serves = |&(page, used): &(usize, usize)| page.abs_diff(target) <= REACH && used + SLOT <= PAGE;
    let index = match pages.iter().position(serves) {
        Some(i) => i,
        None => {
            let page = alloc_near(target)?;
            pages.push((page, 0));
            pages.len() - 1
        }
    };
    let (page, used) = pages[index];
    let relay = page + used;
    let copy = relay + JUMP_LEN;

    let mut code = Vec::with_capacity(SLOT);
    code.extend_from_slice(&JUMP);
    code.extend_from_slice(&(hook as u64).to_le_bytes());
    code.extend_from_slice(displaced);
    for &at in rip_relative {
        let field = JUMP_LEN + at;
        let old = i32::from_le_bytes(code[field..field + 4].try_into().unwrap());
        let aimed = (target + at + 4).wrapping_add_signed(old as isize);
        let new = i32::try_from(aimed as i64 - (copy + at + 4) as i64)
            .map_err(|_| format!("RIP target {aimed:#x} out of rel32 reach"))?;
        code[field..field + 4].copy_from_slice(&new.to_le_bytes());
    }
    code.extend_from_slice(&JUMP);
    code.extend_from_slice(&((target + len) as u64).to_le_bytes());
    let jump = i32::try_from(relay as i64 - (target + 5) as i64)
        .map_err(|_| format!("relay {relay:#x} out of rel32 reach"))?;

    unsafe {
        let mut old = 0u32;
        if VirtualProtect(page as *const _, PAGE, PAGE_EXECUTE_READWRITE, &mut old) == 0 {
            return Err(format!("VirtualProtect(relay {page:#x}) failed"));
        }
        std::ptr::copy_nonoverlapping(code.as_ptr(), relay as *mut u8, code.len());
        VirtualProtect(page as *const _, PAGE, PAGE_EXECUTE_READ, &mut old);
        FlushInstructionCache(GetCurrentProcess(), relay as *const _, code.len());
        pages[index].1 = used + SLOT;
        original.store(copy, Ordering::Release);

        if VirtualProtect(target as *const _, len, PAGE_EXECUTE_READWRITE, &mut old) == 0 {
            return Err(format!("VirtualProtect(target {target:#x}) failed"));
        }
        let entry = std::slice::from_raw_parts_mut(target as *mut u8, len);
        entry[0] = 0xE9;
        entry[1..5].copy_from_slice(&jump.to_le_bytes());
        entry[5..].fill(0xCC);
        VirtualProtect(target as *const _, len, old, &mut old);
        FlushInstructionCache(GetCurrentProcess(), target as *const _, len);
    }
    detours.push(InstalledDetour {
        target,
        orig_bytes: displaced.to_vec(),
        relay,
        current_hook: hook,
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicI32;

    static ORIG_A: AtomicUsize = AtomicUsize::new(0);
    static ORIG_B: AtomicUsize = AtomicUsize::new(0);
    static TRACE: AtomicI32 = AtomicI32::new(0);

    unsafe extern "win64" fn hook_a(x: i32) -> i32 {
        TRACE.fetch_add(10, Ordering::Relaxed);
        let orig: unsafe extern "win64" fn(i32) -> i32 =
            unsafe { std::mem::transmute(ORIG_A.load(Ordering::Acquire)) };
        unsafe { orig(x + 1) }
    }

    unsafe extern "win64" fn hook_b(x: i32) -> i32 {
        TRACE.fetch_add(100, Ordering::Relaxed);
        let orig: unsafe extern "win64" fn(i32) -> i32 =
            unsafe { std::mem::transmute(ORIG_B.load(Ordering::Acquire)) };
        unsafe { orig(x * 2) }
    }

    #[test]
    fn chained_detours_run_both_hooks_and_original() {
        // Synthetic target function on an executable page:
        //   8D 41 05   lea eax, [rcx + 5]
        //   90 90      nop; nop
        //   C3         ret
        let code: [u8; 6] = [0x8D, 0x41, 0x05, 0x90, 0x90, 0xC3];
        let page = unsafe { VirtualAlloc(std::ptr::null(), PAGE, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE) };
        assert!(!page.is_null());
        unsafe {
            std::ptr::copy_nonoverlapping(code.as_ptr(), page as *mut u8, code.len());
            FlushInstructionCache(GetCurrentProcess(), page, code.len());
            detour(page as usize, &code[..5], &[], hook_a as *const () as usize, &ORIG_A).unwrap();
            detour(page as usize, &code[..5], &[], hook_b as *const () as usize, &ORIG_B).unwrap();
            let f: unsafe extern "win64" fn(i32) -> i32 = std::mem::transmute(page);
            // hook_b(3) -> hook_a(6) -> orig(7) = 12
            assert_eq!(f(3), 12);
        }
        assert_eq!(TRACE.load(Ordering::Relaxed), 110);
    }
}
