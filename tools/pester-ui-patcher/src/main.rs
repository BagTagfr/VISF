//! Standalone 1-click Pester & Fappages UI Art Patcher (`Pester-UI-Patcher.exe`).
//!
//! Double-click (GUI mode):
//!   - Auto-detects the GTA 6 folder from a sibling `game-dir.txt` (LARP) or `launcher-config.json`
//!     (VODKA) if present, otherwise opens a native Windows folder picker for your `GTA 6` folder.
//!   - If stock: backs up `data\ttdb\ui\ttdb_ui.ttpf.bbc-orig` and patches ONLY the 22 unused UI
//!     slots (20 Pester portraits + custom Pester Tinder-flame & Fappages "FP" app icons).
//!   - If already patched: offers 1-click Restore to stock.
//!
//! CLI mode:
//!   Pester-UI-Patcher.exe --status <gta6-folder-or-ttpf>
//!   Pester-UI-Patcher.exe --patch <gta6-folder-or-ttpf>
//!   Pester-UI-Patcher.exe --restore <gta6-folder-or-ttpf>
//!   Pester-UI-Patcher.exe --patch-copy <src-gta6-folder-or-ttpf> <dst-ttpf>

use std::path::{Path, PathBuf};
use std::time::Instant;

use pester_ui_patcher::{
    PatchState, apply_patch_in_place, inspect, restore_original, write_patched_copy,
};

fn read_vodka_game_dir(cfg_path: &Path) -> Option<PathBuf> {
    let text = std::fs::read_to_string(cfg_path).ok()?;
    let key = "\"gameDir\"";
    let idx = text.find(key)?;
    let rest = &text[idx + key.len()..];
    let colon = rest.find(':')?;
    let after = rest[colon + 1..].trim_start();
    if !after.starts_with('"') {
        return None;
    }
    let mut out = String::new();
    let mut chars = after[1..].chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            if let Some(esc) = chars.next() {
                out.push(esc);
            }
        } else if c == '"' {
            break;
        } else {
            out.push(c);
        }
    }
    if out.is_empty() {
        None
    } else {
        Some(PathBuf::from(out))
    }
}

fn auto_detect_game_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    let dirs = [Some(dir), dir.parent()];
    for d in dirs.into_iter().flatten() {
        // VODKA launcher-config.json
        if let Some(p) = read_vodka_game_dir(&d.join("launcher-config.json")) {
            if inspect(&p).state != PatchState::NotFound {
                return Some(p);
            }
        }
        // LARP game-dir.txt
        if let Ok(text) = std::fs::read_to_string(d.join("game-dir.txt")) {
            if let Some(line) = text
                .lines()
                .map(str::trim)
                .find(|l| !l.is_empty() && !l.starts_with('#'))
            {
                let p = PathBuf::from(line.trim_matches('"'));
                if inspect(&p).state != PatchState::NotFound {
                    return Some(p);
                }
            }
        }
    }
    if inspect(dir).state != PatchState::NotFound {
        return Some(dir.to_path_buf());
    }
    None
}

fn run_cli(args: &[String]) -> i32 {
    let cmd = args[0].as_str();
    match cmd {
        "--status" if args.len() >= 2 => {
            let info = inspect(Path::new(&args[1]));
            println!("State: {:?}", info.state);
            println!("File: {}", info.ttpf_path.display());
            println!("Backup: {}", info.backup_exists);
            if let Some(h) = info.chunks_sha256 {
                println!("22-Slot SHA-256: {h}");
            }
            println!("Detail: {}", info.detail);
            0
        }
        "--patch" if args.len() >= 2 => {
            let t0 = Instant::now();
            match apply_patch_in_place(Path::new(&args[1]), |msg| println!("[patch] {msg}")) {
                Ok(rep) => {
                    if rep.already_patched {
                        println!("Already patched (sha256={}).", rep.chunks_sha256);
                    } else {
                        println!(
                            "Patched {} slots in {:.2}s (delta={} bytes, backup_created={}, sha256={}).",
                            rep.slots_patched,
                            t0.elapsed().as_secs_f64(),
                            rep.delta_bytes,
                            rep.backup_created,
                            rep.chunks_sha256
                        );
                    }
                    0
                }
                Err(e) => {
                    eprintln!("ERROR: {e}");
                    1
                }
            }
        }
        "--restore" if args.len() >= 2 => {
            match restore_original(Path::new(&args[1]), |msg| println!("[restore] {msg}")) {
                Ok(()) => {
                    println!("Restored stock ttdb_ui.ttpf.");
                    0
                }
                Err(e) => {
                    eprintln!("ERROR: {e}");
                    1
                }
            }
        }
        "--patch-copy" if args.len() >= 3 => {
            let t0 = Instant::now();
            match write_patched_copy(
                Path::new(&args[1]),
                Path::new(&args[2]),
                |msg| println!("[patch-copy] {msg}"),
            ) {
                Ok(rep) => {
                    println!(
                        "Wrote patched copy ({} slots) in {:.2}s (delta={} bytes, sha256={}).",
                        rep.slots_patched,
                        t0.elapsed().as_secs_f64(),
                        rep.delta_bytes,
                        rep.chunks_sha256
                    );
                    0
                }
                Err(e) => {
                    eprintln!("ERROR: {e}");
                    1
                }
            }
        }
        _ => {
            eprintln!("Usage:");
            eprintln!("  Pester-UI-Patcher.exe                     (interactive folder picker)");
            eprintln!("  Pester-UI-Patcher.exe --status <dir>");
            eprintln!("  Pester-UI-Patcher.exe --patch <dir>");
            eprintln!("  Pester-UI-Patcher.exe --restore <dir>");
            eprintln!("  Pester-UI-Patcher.exe --patch-copy <src> <dst>");
            2
        }
    }
}

fn run_gui() -> i32 {
    let picked = match auto_detect_game_dir() {
        Some(p) => {
            let ans = rfd::MessageDialog::new()
                .set_title("VISF — Pester & Fappages UI Art Patcher")
                .set_description(&format!(
                    "Detected GTA 6 folder:\n{}\n\nUse this folder? (Click No to pick a different folder.)",
                    p.display()
                ))
                .set_buttons(rfd::MessageButtons::YesNoCancel)
                .show();
            match ans {
                rfd::MessageDialogResult::Yes => p,
                rfd::MessageDialogResult::No => match rfd::FileDialog::new()
                    .set_title("Select your GTA 6 game folder (containing data\\ttdb\\ui\\ttdb_ui.ttpf)")
                    .pick_folder()
                {
                    Some(d) => d,
                    None => return 0,
                },
                _ => return 0,
            }
        }
        None => match rfd::FileDialog::new()
            .set_title("Select your GTA 6 game folder (containing data\\ttdb\\ui\\ttdb_ui.ttpf)")
            .pick_folder()
        {
            Some(d) => d,
            None => return 0,
        },
    };

    let info = inspect(&picked);
    match info.state {
        PatchState::Stock => {
            let ok = rfd::MessageDialog::new()
                .set_title("Apply Pester & Fappages UI Art Patch?")
                .set_description(&format!(
                    "Found GTA 6 UI archive:\n{}\n\nThis will:\n• Back up your original file to ttdb_ui.ttpf.bbc-orig\n• Patch ONLY 22 unused slots with 20 AI Pester dating profile portraits + custom Pester (flame) and Fappages (\"FP\") phone app icons\n• Leave all stock GTA 6 UI, missions, and HUD textures untouched\n\nMake sure GTA 6 is closed. Continue?",
                    info.ttpf_path.display()
                ))
                .set_buttons(rfd::MessageButtons::YesNo)
                .show();
            if ok != rfd::MessageDialogResult::Yes {
                return 0;
            }
            println!("Patching {} ...", info.ttpf_path.display());
            let t0 = Instant::now();
            match apply_patch_in_place(&picked, |m| println!("  {m}")) {
                Ok(rep) => {
                    rfd::MessageDialog::new()
                        .set_title("Pester & Fappages UI Art Patch Complete")
                        .set_description(&format!(
                            "Successfully patched {} slots in {:.1}s!\n\nFile: {}\nOriginal backup saved as ttdb_ui.ttpf.bbc-orig.\n\nLaunch GTA 6 normally — Pester portraits and custom Pester & Fappages app icons will now appear on Jason's phone.",
                            rep.slots_patched,
                            t0.elapsed().as_secs_f64(),
                            info.ttpf_path.display(),
                        ))
                        .set_buttons(rfd::MessageButtons::Ok)
                        .show();
                    0
                }
                Err(e) => {
                    rfd::MessageDialog::new()
                        .set_level(rfd::MessageLevel::Error)
                        .set_title("Patch Failed")
                        .set_description(&e)
                        .set_buttons(rfd::MessageButtons::Ok)
                        .show();
                    1
                }
            }
        }
        PatchState::Patched => {
            if info.backup_exists {
                let ans = rfd::MessageDialog::new()
                    .set_title("Already Patched")
                    .set_description(&format!(
                        "The Pester & Fappages UI art patch is ALREADY installed at:\n{}\n\nDo you want to RESTORE the original stock ttdb_ui.ttpf from backup?",
                        info.ttpf_path.display()
                    ))
                    .set_buttons(rfd::MessageButtons::YesNo)
                    .show();
                if ans == rfd::MessageDialogResult::Yes {
                    match restore_original(&picked, |m| println!("  {m}")) {
                        Ok(()) => {
                            rfd::MessageDialog::new()
                                .set_title("Restored Original UI Archive")
                                .set_description("Original stock ttdb_ui.ttpf has been restored.")
                                .set_buttons(rfd::MessageButtons::Ok)
                                .show();
                        }
                        Err(e) => {
                            rfd::MessageDialog::new()
                                .set_level(rfd::MessageLevel::Error)
                                .set_title("Restore Failed")
                                .set_description(&e)
                                .set_buttons(rfd::MessageButtons::Ok)
                                .show();
                            return 1;
                        }
                    }
                }
            } else {
                rfd::MessageDialog::new()
                    .set_title("Already Patched")
                    .set_description(&format!(
                        "The Pester & Fappages UI art patch is already installed at:\n{}",
                        info.ttpf_path.display()
                    ))
                    .set_buttons(rfd::MessageButtons::Ok)
                    .show();
            }
            0
        }
        PatchState::NotFound | PatchState::Unknown => {
            rfd::MessageDialog::new()
                .set_level(rfd::MessageLevel::Error)
                .set_title("Cannot Patch Folder")
                .set_description(&format!(
                    "{}\n\nPlease pick your GTA 6 game folder (the folder containing data\\ttdb\\ui\\ttdb_ui.ttpf).",
                    info.detail
                ))
                .set_buttons(rfd::MessageButtons::Ok)
                .show();
            1
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = if args.is_empty() { run_gui() } else { run_cli(&args) };
    std::process::exit(code);
}
