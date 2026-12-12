//! Standalone universal DLL bundle (`bbc_mods.dll`) for **VISF (VI Sex Framework — WIP)** + Mod Settings.
//!
//! Loaded automatically by `xinput1_4.dll` right before the title's entry point executes — works
//! unmodified across LARP v1.2.2+ (NVIDIA and AMD) without ever recompiling or replacing `larp.exe`.

pub(crate) mod larp_loader;
mod self_bootstrap;

use std::fs::OpenOptions;
use std::path::PathBuf;
use std::sync::Once;
use std::sync::atomic::AtomicUsize;

static INIT_ONCE: Once = Once::new();

fn detour_bridge(
    target: usize,
    entry: &[u8],
    rip_rel: &[usize],
    hook: usize,
    original: &AtomicUsize,
) -> Result<(), String> {
    // SAFETY: called before the title starts executing.
    unsafe { larp_loader::detour(target, entry, rip_rel, hook, original) }
}

fn init_logging() {
    let log_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(PathBuf::from))
        .map(|d| {
            if d.file_name().is_some_and(|n| n.eq_ignore_ascii_case("bin")) {
                d.parent().map(PathBuf::from).unwrap_or(d)
            } else {
                d
            }
        })
        .unwrap_or_else(|| PathBuf::from("."))
        .join("logs");
    let _ = std::fs::create_dir_all(&log_dir);
    let log_path = log_dir.join("visf.log");
    if let Ok(file) = OpenOptions::new().create(true).write(true).truncate(true).open(&log_path) {
        let _ = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_target(false)
            .with_writer(std::sync::Mutex::new(file))
            .try_init();
    }
}

/// Entry point called by `xinput1_4.dll` on the title main thread right before the title starts.
#[unsafe(no_mangle)]
pub extern "C" fn bbc_mod_init(base: usize, tls_index: u32) {
    INIT_ONCE.call_once(|| {
        init_logging();
        tracing::info!(
            "VISF (VI Sex Framework) v{} initializing (base={base:#x}, tls_index={tls_index})",
            env!("CARGO_PKG_VERSION")
        );
        bbc_mods::host::set_detour(detour_bridge);
        bbc_mods::host::set_title_tls_index(tls_index);
        intimacy::install(base);
        bbc_mods::pause_entries::install(base);
        tracing::info!("VISF: initialized cleanly");
    });
}
