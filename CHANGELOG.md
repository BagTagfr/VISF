# VISF Changelog

## v0.1.5-wip (2026-12-12)
- **NEW — Fappages (Native Backpages-Parody Smartphone App):**
  - Injects a native **`Fappages`** app tile onto Jason's smartphone home screen (with native `Fappages` app name pill on `TXT_AppName` / `GRD_AppName` via `UIDataModel::PushPropertyToTarget`, full KB+M & controller support, zero savegame mutation).
  - Features **10 Vice City escorts** (*Pricilla Pace, MonaLi$a, Jada, Kat, Sassy, Honey, Angel, Malena, Amber, Vicki*) with native in-game portraits (`ttdb_ui.ttpf`), classic mobile Backpage classifieds feed & ad detail pages, native **`Text <Name> to Book ($...)`** `CUiPrompt` handoff into **WhatUp!**, live escort arrival/pickup companion AI, real wallet cash deduction when sending an escort home, and exact skin-tone-matched nipples, areolas, and whitelisted `@123e010` female genitals.
  - **Mandy's Contact & WhatUp! Profile Picture:** Updated Mandy's avatar from generic `CONTACT_DEFAULT` to GTA 6's built-in stock `CONTACT_MANDY` portrait (`0x70274b59cd285231`).
- **Hair & Clothing Physics Stability:**
  - Suppressed SMH strand-hair simulation/colliders during paired scenes and cleared stale standing `CAnimDirectorComponentSecMo` body colliders (`[secmo + 0xC4] = 0`) so kneeling/lying hair never stretches or deforms against frozen standing capsules.
- **Floor & Furniture Boundary Collision Fixes:**
  - Added synchronous native `WorldProbe` raycasts (`0x1451AE520`, flags `0x2084` / `0x4`) to probe surface height and wall/furniture clearance when anchoring scenes, automatic per-stage lying floor-clearance lift, and wall-sliding / floor-clamped scene nudging.
- **Escort Look Streaming & Reliability Fixes:**
  - Expanded look matching to scan all outfit looks (`0..512`) with default-look fallback, switched `RVA_LOAD_LOOK` to native `flags = 0x22` with resolved 12-byte look readback, tracked nude-pack preloading by `model_num` (fixing `CPedPool` pointer reuse across consecutive escorts), and latched the booked escort index across WhatUp! typing animations.
- **Live-verified in-game** on both **VODKA** and **LARP** (`36/36 hooks placed`, native `Fappages` home banner, all 10 escorts spawning cleanly with zero crashes, skin-tone-matched genitals, hair & floor/furniture collision fixes, and real cash deduction).

## v0.1.4-wip (2026-12-12)
- **Fixed Mandy's broken / mismatched nipple texture during scenes (fixes [bbc-mods#10](https://github.com/fxceless/bbc-mods/issues/10)):**
  - Root cause: `mods/intimacy/src/undress.rs` was still equipping Vicki's pale 3-piece chest (`0xC4F3_ABEA` nipples + `0xB6EB_5CA8` areolas + `0xCE4D_EE0E` stage skin) on Mandy instead of Mandy's own tone-matched nipple mesh, causing a pale polygonal cap on top of Mandy's patched areolas.
  - Fix: VISF now equips Mandy's exact tone-matched `fr1` nipple piece (`0x768F_20FB` in `SLOT_BODYNIPPLES`, sharing diffuse `27d85c83d55837f1` with Mandy's `bodyuppers` and `Mandy-Areola-Patcher`), blending seamlessly on both LARP and VODKA without needing to re-run the patcher.
- **Full VODKA Compatibility Layer Support (v0.6.3+):**
  - Added non-invasive `GetRawInputData` host IAT tap in `mods/intimacy/src/mouse.rs` when the host runner (`vodka.exe`) already owns raw mouse input, so VISF orbit camera mouse look works cleanly without stealing raw mouse aiming from VODKA's aiming thread.
  - Added flat-layout `mods.ini` support (`src/switches.rs`) and `bbc_loader_active` / GUI-launcher guard in `xinput1_4.dll` (skips IAT patching inside `vodka-launcher.exe`) plus self-bootstrapping fallback in `bbc_mods.dll`.
- **Live-verified in-game:** Verified on VODKA v0.6.3 (`fem_gen=true(item=0x1ee1efb2,mandy_def=true)`, `nipples=true(item=0x768f20fb,mandy_def=true)`, `sharing host raw mouse input via GetRawInputData IAT tap`, clean post-exit restore).

## v0.1.3-wip (2026-12-12)
- **Gamepad & Keyboard Whole-Scene Positioning (fixes [bbc-mods#8](https://github.com/fxceless/bbc-mods/issues/8)):**
  - Added smooth camera-relative whole-scene positioning on controller so you can move/lift/rotate both actors together out of furniture/walls: **Hold `RB` + Left Stick** (move Left/Right/Forward/Back), **Hold `RB` + Right Stick Up/Down** or **D-Pad Up/Down** (move Up/Down), **Hold `RB` + Right Stick Left/Right** or **D-Pad Left/Right** (rotate scene), **Hold `RB` + `L3`/`R3`** (reset).
  - Keyboard parity: `Numpad 0` now cycles `Whole Scene (Both)` / `Partner (Mandy)` / `Player (Jason)` (`Shift + Numpad` always moves whole scene), plus `Numpad /` & `*` to rotate.
  - Preserves scene position across stage/pack switches and keeps Orbit camera steady in world space while rotating.
- **Hide In-Scene UI / Status Notifications toggle (fixes [bbc-mods#9](https://github.com/fxceless/bbc-mods/issues/9)):**
  - Added **`Scene Status Notifications`** (`intimacy.scene_toasts`, default ON) in **Pause Menu → Mod Settings → Intimacy** so you can turn off all camera/POV/stage/speed/outfit popups for a clean HUD.
- **Pack Discovery & T-Pose Safeguard:**
  - Expanded `packs_dir()` to search both standard (`bin\larp.exe`) and flat (`larp.exe` in root) layouts as well as DLL-relative `mods\intimacy\packs\` paths, skipping empty folders.
  - Removed the broken 5-bone T-pose placeholder fallback — if `.panim` packs are missing, VISF now logs the exact expected path and shows a clear notification instead of running a broken pose.

## v0.1.2-wip (2026-12-11)
- **Fixed keyboard/mouse & custom `controls.ini` activation on Mandy's native safehouse prompts (*Spend Time With Mandy* / *Send Mandy Home*):**
  - Replaced hardcoded `E` / `G` and raw XInput polling with native reading of each registered `CUiPrompt`'s own `CStandardPromptMode` (`[prompt + 0xC40]`, pressed bit `+0x10` bit 0 & progress `+0x14`) updated directly by GTA 6's `CControl`.
  - Pressing whatever keycap or button GTA 6 displays on the prompt (e.g. `F` / `E`, `B` / `MOUSE3`, custom `controls.ini`, default keyboard, Xbox `Y`/`X`, or PlayStation DualSense) now triggers natively, with a release-armed latch so holding `F`/`Y` to exit a vehicle never accidentally fires the prompt.
- **Live-verified in-game:** Both Mandy's native KB+M safehouse prompts and her skin-tone-matched vagina (`0x1EE1_EFB2`), nipples, and areolas verified active in live runtime logs (`fem_gen=true(item=0x1ee1efb2)`, zero drops, clean outfit restore on exit).

## v0.1.1-wip (2026-12-11)
- **Fixed Mandy's skin-tone-matched vagina (`0x1EE1_EFB2`) actually rendering during VISF scenes:**
  - Root cause: GTA 6's clothing composer (`req_add` at `0x141D8E120`) checks each genitals piece's `0x92f4b557` token (`0x143E49960`) against a global whitelist (`0x1478A94E0`) where Rockstar only hardcoded Jason and Lucia (`0x142773FF0`), silently dropping Mandy's `0x1EE1_EFB2` (`packs.rpf@3a60010`, lower diffuse `0x02c1b0930d8c1f3f`).
  - Fix: VISF now registers Mandy's `0x1EE1_EFB2` token via GTA 6's own `0x142776A40` under the clothing lock (`0x147895AB8`) right before applying her nude outfit, so her real sculpted, skin-tone-matched vagina mesh attaches cleanly on the first try with zero drops.

## v0.1.0-wip (2026-12-11)
- Initial WIP standalone release of **VISF (VI Sex Framework)** with Mandy (*Pipework* sink mission hook + post-Pipework native Contacts & WhatUp! Bootycall), 19 paired animations across 2 bundled `.panim` packs, breast/booty physics, facial expressions, native VOFX voice audio, orbit/POV camera, and standalone `Mandy-Areola-Patcher.exe`.
