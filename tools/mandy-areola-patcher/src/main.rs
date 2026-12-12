//! Standalone 1-click Mandy Skin/Areola Texture Patcher (`Mandy-Areola-Patcher.exe`).
//!
//! Double-click (GUI mode):
//!   - Auto-detects the GTA 6 folder from a sibling `game-dir.txt` if present, otherwise opens a
//!     native Windows folder picker for your `GTA 6` folder.
//!   - If stock: backs up `ttdb_peds_1_3.ttpf.bbc-orig` and applies the Mandy areola patch.
//!   - If already patched: offers 1-click Restore to stock.
//!
//! CLI mode:
//!   Mandy-Areola-Patcher.exe --status <gta6-folder-or-ttpf>
//!   Mandy-Areola-Patcher.exe --patch <gta6-folder-or-ttpf>
//!   Mandy-Areola-Patcher.exe --restore <gta6-folder-or-ttpf>

use std::path::{Path, PathBuf};
use std::time::Instant;

use mandy_areola_patcher::{PatchState, apply_patch_in_place, inspect, restore_original};

fn auto_detect_game_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    for cand in [dir.join("game-dir.txt"), dir.parent().map(|p| p.join("game-dir.txt")).unwrap_or_default()] {
        if let Ok(text) = std::fs::read_to_string(&cand) {
            if let Some(line) = text.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with('#')) {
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
            if let Some(h) = info.mip0_sha256 {
                println!("Mip0 SHA-256: {h}");
            }
            println!("Detail: {}", info.detail);
            0
        }
        "--patch" if args.len() >= 2 => {
            let t0 = Instant::now();
            match apply_patch_in_place(Path::new(&args[1]), |msg| println!("[patch] {msg}")) {
                Ok(rep) => {
                    if rep.already_patched {
                        println!("Already patched (mip0 sha256={}).", rep.mip0_sha256);
                    } else {
                        println!(
                            "Patched in {:.2}s (mip0 blocks={}, mip1 blocks={}, delta={} bytes, backup_created={}, mip0 sha256={}).",
                            t0.elapsed().as_secs_f64(),
                            rep.mip0_blocks_changed,
                            rep.mip1_blocks_changed,
                            rep.delta_bytes,
                            rep.backup_created,
                            rep.mip0_sha256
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
                    println!("Restored stock ttdb_peds_1_3.ttpf.");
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
            match mandy_areola_patcher::write_patched_copy(
                Path::new(&args[1]),
                Path::new(&args[2]),
                |msg| println!("[patch-copy] {msg}"),
            ) {
                Ok(rep) => {
                    println!(
                        "Wrote patched copy in {:.2}s (mip0 blocks={}, mip1 blocks={}, delta={} bytes, mip0 sha256={}).",
                        t0.elapsed().as_secs_f64(),
                        rep.mip0_blocks_changed,
                        rep.mip1_blocks_changed,
                        rep.delta_bytes,
                        rep.mip0_sha256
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
            eprintln!("  Mandy-Areola-Patcher.exe                  (interactive folder picker)");
            eprintln!("  Mandy-Areola-Patcher.exe --status <dir>");
            eprintln!("  Mandy-Areola-Patcher.exe --patch <dir>");
            eprintln!("  Mandy-Areola-Patcher.exe --restore <dir>");
            2
        }
    }
}

fn run_gui() -> i32 {
    let picked = match auto_detect_game_dir() {
        Some(p) => {
            let ans = rfd::MessageDialog::new()
                .set_title("BBC Mods — Mandy Skin/Areola Patcher")
                .set_description(&format!(
                    "Detected GTA 6 folder:\n{}\n\nUse this folder? (Click No to pick a different folder.)",
                    p.display()
                ))
                .set_buttons(rfd::MessageButtons::YesNoCancel)
                .show();
            match ans {
                rfd::MessageDialogResult::Yes => p,
                rfd::MessageDialogResult::No => match rfd::FileDialog::new()
                    .set_title("Select your GTA 6 game folder (containing data\\ttdb\\peds\\ttdb_peds_1_3.ttpf)")
                    .pick_folder()
                {
                    Some(d) => d,
                    None => return 0,
                },
                _ => return 0,
            }
        }
        None => match rfd::FileDialog::new()
            .set_title("Select your GTA 6 game folder (containing data\\ttdb\\peds\\ttdb_peds_1_3.ttpf)")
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
                .set_title("Apply Mandy Skin/Areola Patch?")
                .set_description(&format!(
                    "Found stock GTA 6 texture:\n{}\n\nThis will:\n• Back up your original file to ttdb_peds_1_3.ttpf.bbc-orig\n• Patch ONLY Mandy's chest diffuse texture (#988) with tone-matched rosy-tan areolas\n• Leave Lucia, Vicki, and all other textures untouched\n\nMake sure GTA 6 is closed. Continue?",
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
                        .set_title("Mandy Areola Patch Complete")
                        .set_description(&format!(
                            "Successfully patched in {:.1}s!\n\nFile: {}\nChanged blocks: {} (mip0) / {} (mip1)\nOriginal backup saved as ttdb_peds_1_3.ttpf.bbc-orig.\n\nLaunch GTA 6 normally — Mandy's areolas will now appear in-game.",
                            t0.elapsed().as_secs_f64(),
                            info.ttpf_path.display(),
                            rep.mip0_blocks_changed,
                            rep.mip1_blocks_changed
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
                        "Mandy's skin/areola patch is ALREADY installed at:\n{}\n\nDo you want to RESTORE the original stock texture from backup?",
                        info.ttpf_path.display()
                    ))
                    .set_buttons(rfd::MessageButtons::YesNo)
                    .show();
                if ans == rfd::MessageDialogResult::Yes {
                    match restore_original(&picked, |m| println!("  {m}")) {
                        Ok(()) => {
                            rfd::MessageDialog::new()
                                .set_title("Restored Original Texture")
                                .set_description("Original stock ttdb_peds_1_3.ttpf has been restored.")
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
                        "Mandy's skin/areola patch is already installed at:\n{}",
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
                    "{}\n\nPlease pick your GTA 6 game folder (the folder containing data\\ttdb\\peds\\ttdb_peds_1_3.ttpf).",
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
