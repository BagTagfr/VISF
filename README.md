# VISF — VI Sex Framework (WIP)

> **Work In Progress (WIP):** VISF is under active development. The current release features **Mandy** (the *Pipework* sink mission branch + native Contacts & WhatUp! Bootycall companion flow), **Fappages** (a native Backpages-parody smartphone app with 10 bookable Vice City escorts), and 19 paired animations across 2 drop-in `.panim` packs. **More partners, story hooks, animation packs, and customization options will be added in future updates.**
>
> **Compatibility Warning:** While VISF is in WIP, running it alongside other mods may potentially cause bugs or conflicts. If you run into unexpected behavior, test VISF standalone or disable other mods in **Pause Menu → Mod Settings**.

**VISF (VI Sex Framework)** is a native paired-animation and intimacy framework for GTA 6 running on **[LarpCity (LARP)](https://github.com/larpcity/larp/releases)** and **[VODKA](https://github.com/skuza-oss/vodka/releases)** — built with 100% native engine integration (zero savegame mutation, zero external overlays, full keyboard, mouse, and controller support).

---

## Current Features (v0.1.5-wip)

- **Native Paired Animation Engine (`mods/intimacy`):**
  - Live runtime skeleton pose driver (`crSkeleton::PoseAndUpdateFused`), smooth cross-fade stage transitions, playback speed control, and live actor alignment nudging.
  - Real-time 3D spring-damper **breast & booty jiggle physics** (`SEC_L/R_Full_Breast`, `MH_L/R_Butt`, `BM_pelvisRear`) and **male genital rig posing** (`MH_C_PenisBase..Tip`).
  - Dynamic **FaceEngine facial expressions** (eye-gaze, eyelids, mouth/jaw, oral mouth-lock) and **native GTA 6 VOFX voice audio**.
  - **Scene Orbit & POV Camera** (`Game`, `Free Orbit`, `Jason POV`, `Mandy POV`, `Cinematic Close-Up`) with non-invasive raw mouse sharing (compatible with both LARP and VODKA's aiming thread).
  - **Whole-Scene Positioning & Clean HUD:** Move, lift, and rotate both actors together cleanly out of furniture/walls on controller (`RB` + sticks/D-Pad) or keyboard (`Numpad`), automatic `WorldProbe` floor/wall boundary clearance & lying-stage floor lift, stabilized SMH/SecMo hair physics, plus a **Scene Status Notifications** toggle in **Mod Settings → Intimacy** for a clean HUD.
  - **Atomic outfit stripping & restoration** — strips actors cleanly for scenes and restores every worn piece atomically on exit.
  - **2 Included Drop-In `.panim` Animation Packs (19 Positions):**
    - `mandy_bedroom_core` — 11 positions (Standing Kiss & Foreplay, Kneeling Oral, Missionary Slow/Fast, Mating Press, Cowgirl, Reverse Cowgirl, Doggystyle Slow/Fast, Spooning, Standing Face-to-Face)
    - `billyy_extended` — 8 extended positions (Lotus, Side-by-Side, Prone, Standing From Behind, 69, Laying Oral, Cunnilingus, Amazon)
- **Fappages — Native Smartphone Backpages Parody App (Free-Roam as Jason):**
  - Injects a native **`Fappages`** app icon & banner onto Jason's smartphone home screen with full keyboard, mouse, and controller support.
  - Browse **10 Vice City escorts** (*Pricilla Pace, MonaLi$a, Jada, Kat, Sassy, Honey, Angel, Malena, Amber, Vicki*) with native in-game portraits, classifieds listings, and a native **`Text <Name> to Book ($...)`** prompt that opens a real **WhatUp!** booking chat.
  - Escorts walk up to Jason's crib (or meet at their club for pickup), feature skin-tone-matched nipples, areolas, and female genitals, and deduct their listed rate from Jason's real cash wallet when sent home.
- **Mandy — *Pipework* (`COM_KBOS_NEIGHB`) Mission Hook:**
  - Offers a native in-game choice modal to stay with Mandy after fixing her sink instead of Jason rejecting her, then hands control back cleanly to the mission when finished.
- **Mandy — Native Smartphone Contacts & WhatUp! Bootycall (Post-Pipework Free-Roam):**
  - Automatically unlocks after completing *Pipework* (`COM_KBOS_NEIGHB`) while playing as Jason (stays hidden on pre-Pipework saves).
  - Injects **Mandy** natively into Jason's **Contacts** and **WhatUp!** apps with native typing indicator, reply, and `Text_Alert` chime.
  - **Mode A (Away From Home):** Spawns Mandy outside her Key Lento house with a GPS route; drive over to pick her up — she joins Jason's native `CPedGroup` companion AI, boards and rides in vehicles naturally, and follows you home.
  - **Mode B (At Jason's Crib):** Mandy walks right up the stairs to your deck/house in ~5 seconds via native navmesh.
  - **Native Safehouse Prompts:** On foot at any safehouse near Mandy, press the displayed native prompt key/button (e.g. **`F` / `E` / `Y`** for *Spend Time With Mandy*, **`B` / `MOUSE3` / `X`** for *Send Mandy Home* — respects any custom `controls.ini`, Xbox, or DualSense layout automatically). Prompts hide inside vehicles so `F`/`Y` exits cars cleanly.

---

## Mandy Complete Body Setup (Areolas + Nipples + Skin-Tone-Matched Vagina)

To get the exact complete Mandy body (matching rosy-tan areolas, nipples, and skin-tone-matched vagina):

1. **Skin-Tone-Matched Vagina & Nipples (Automatic in VISF — No Extra Step Required):**
   - VISF automatically streams and equips Mandy's exact **skin-tone-matched `fr1` vagina (`0x1EE1_EFB2`, lower diffuse `0x02c1b0930d8c1f3f`, byte-for-byte match to Mandy's `bodylowers`)** and **Mandy-tone nipples (`0x768F_20FB`)** at runtime whenever a scene starts, and removes them cleanly on exit.
2. **Matching Rosy-Tan Chest Areolas (1-Click Patcher — Required Once):**
   - Stock GTA 6 ships Mandy's chest diffuse texture (`#988` inside `data\ttdb\peds\ttdb_peds_1_3.ttpf`) with smooth, unpainted skin over the chest area.
   - Run the included **`Mandy-Areola-Patcher.exe`** (from **[Releases](../../releases)**) — **or** if you use **[BBC Mod Manager](https://github.com/fxceless/bbc-mods/releases)**, open **Mods → VISF (VI Sex Framework — WIP)** and click **Apply Mandy Areola Patch**:
     1. Close GTA 6 / LARP first.
     2. Double-click **`Mandy-Areola-Patcher.exe`** and pick your GTA 6 game folder (the folder containing `game_scarlett_master.exe` and `data\ttdb\peds\ttdb_peds_1_3.ttpf`).
     3. Click **Apply Patch** (takes ~2 seconds).
     4. It verifies the stock chunk SHA-256, backs up your original file to `data\ttdb\peds\ttdb_peds_1_3.ttpf.bbc-orig`, patches **only** Mandy's chest diffuse (`#988`), and verifies the patched output. You can click **Restore** anytime to go back to 100% stock.
   - *Zero copyrighted Rockstar game assets are redistributed — the patcher modifies your own local file procedurally.*

---

## Installation

### Option 1: Via BBC Mod Manager (Recommended)

1. Download **`BBC-Mod-Manager.exe`** (`v0.3.15+`) from **[fxceless/bbc-mods Releases](https://github.com/fxceless/bbc-mods/releases)**.
2. In Step 1, pick **LARP** or **VODKA** (BBC Mod Manager auto-detects both and lets you switch in 1 click) and click **Install** — this installs the universal DLL loader, VISF, and both `.panim` animation packs into the exact layout for LARP or VODKA automatically.
3. Open the **Mods** tab → **VISF (VI Sex Framework — WIP)** → turn on **Intimacy Framework** (and apply the **1-click Mandy Areola Patch** right on the same tab — auto-detects your GTA 6 folder from `game-dir.txt` on LARP or `launcher-config.json` on VODKA).
4. Click **Play** (or **Open VODKA** on VODKA to launch `vodka-launcher.exe`). *(If you have other mods enabled and hit any glitches, try disabling other mods while using VISF.)*

### Option 2: Standalone Manual Install (VISF Only — Zero Other Mods)

1. Download **`VISF-v0.1.5-wip.zip`** and **`Mandy-Areola-Patcher.exe`** from **[VISF Releases](../../releases)**.
2. Extract **`VISF-v0.1.5-wip.zip`** into your compatibility layer folder:
   - **LARP:** extract directly into your LARP root folder (`bin\xinput1_4.dll`, `bin\bbc_mods.dll`, `mods\intimacy\packs\...` — never replaces `bin\larp.exe`).
   - **VODKA (flat layout):** place `xinput1_4.dll` and `bbc_mods.dll` next to `vodka.exe` in your VODKA root folder, and keep `mods\intimacy\packs\...` in the VODKA root folder (or use **BBC Mod Manager** to install automatically).
3. Run **`Mandy-Areola-Patcher.exe`** once to add Mandy's matching chest areolas (see above).
4. Launch GTA 6, open **Pause Menu → Mod Settings → Intimacy**, and toggle **Intimacy Framework** ON (or set `intimacy.enabled=1` in `mods.ini`).

---

## In-Game Controls

| Action | Keyboard | Controller |
| --- | --- | --- |
| Start with Mandy at Safehouse | Prompt key (`F` / `E` per `controls.ini`) | `Y` (on foot near Mandy) |
| Send Mandy Home | Prompt key (`B` / `MOUSE3` per `controls.ini`) | `X` (on foot near Mandy) |
| Accept Mandy after *Pipework* Sink | Native Choice Modal / `F7` | Native Choice Modal |
| Quick Replay Trigger (nearby Mandy/NPC) | `F8` | `LB + D-Pad Up` |
| Next / Previous Animation Stage | `]` / `[` or `PgUp` / `PgDn` | `LB + D-Pad Right / Left` |
| Speed Up / Slow Down | `+` / `-` | `LB + D-Pad Up / Down` |
| Cycle Scene Camera (Orbit / POV / Close-Up) | `F6` | `LB + RB` |
| Orbit Camera Pitch / Yaw / Zoom | Mouse or `I/J/K/L` + `O/P` | Right Stick + `LT`/`RT` |
| Move / Lift / Rotate Whole Scene | `Numpad 4/6/8/2/7/9`, `/`/`*` (`Numpad 0` target, `5` reset) | Hold `RB` + Left Stick (move), `RB` + Right Stick/D-Pad (height & rotate), `RB` + `L3`/`R3` (reset) |
| Cycle Undress Level | `F9` | `LB + Y` |
| Adjust Erection Angle | `Numpad 1/3` | — |
| Hide Scene Status Notifications | **Mod Settings → Intimacy → Scene Status Notifications** | **Mod Settings → Intimacy → Scene Status Notifications** |
| End Scene Cleanly | `Backspace` (recommended on VODKA) or `F10` | `LB + B` |

> **VODKA note:** VODKA binds `F7` (First Person) and `F10` (Overlay) natively — use the native in-game prompt/modal to start scenes and **`Backspace`** (or controller **`LB + B`**) to exit cleanly on VODKA.

---

## Custom Animation Packs

See [`tools/intimacy/README.md`](tools/intimacy/README.md) for converting Blender `.glb` or paired animation packs into drop-in `.panim` files under `mods/intimacy/packs/<pack_id>/`.

---

## Roadmap (Planned Future Updates)

- Additional partners (Lucia, Vicki, and more NPCs/companions)
- Expanded phone conversations, hangout locations, and safehouse spots
- More animation packs, stages, and customization options
- Tighter active-mission detection and compatibility polish with other BBC mods

---

## License

Licensed under **GPL-3.0-or-later** ([`LICENSE`](LICENSE)). Contains zero copyrighted game files, textures, or executables.
