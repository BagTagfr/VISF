# VISF — VI Sex Framework (WIP)

> **Work In Progress (WIP):** VISF is under active development. The current release supports **BOTH playable protagonists (Jason & Lucia — including Character-Swapped Mandy & Vicki)**, **Real Crib Furniture** across **15 safehouses** (beds, couches, chairs, tables, and kitchen counters), **Public & Alley Walls** anywhere in Leonida, **Parked Car Sex & Open Pickup Truck Beds**, **Pester** (20 women for Jason / 12 men for Lucia), **Fappages** (10 female escorts for Jason / 10 male escorts for Lucia), **Contacts & WhatUp!** (Mandy for Jason / 6 story males for Lucia), and **135 paired animations across 14 drop-in `.panim` packs**. **More partners, story hooks, animation packs, and customization options will be added in future updates.**
>
> **Compatibility Warning:** While VISF is in WIP, running it alongside other mods may potentially cause bugs or conflicts. If you run into unexpected behavior, test VISF standalone or disable other mods in **Pause Menu → Mod Settings**.

> [!IMPORTANT]
> **No Support for Third-Party Mods or Other Frameworks:** We do **not** provide support or compatibility for other mods or other people's frameworks/loaders. Do **not** ask or open issues requesting support for external mods or frameworks — it will not happen.

**VISF (VI Sex Framework)** is a native paired-animation and intimacy framework for GTA 6 running on **[LarpCity (LARP)](https://github.com/larpcity/larp/releases)** and **[VODKA](https://github.com/skuza-oss/vodka/releases)** — built with 100% native engine integration (zero savegame mutation, zero external overlays, full keyboard, mouse, and controller support).

---

## Fork: Oral Addon Phase 1 (Source-Only)

This repository is a fork of [fxceless/VISF](https://github.com/fxceless/VISF) (`BagTagfr/VISF`) on branch `feat/oral-addon-phase1`. It contains **source code only** for the Phase 1 oral addon on top of upstream `v0.1.11-wip`; no binaries, settings captures, logs, build output, or game files are included.

### What changed relative to upstream

- **`crates/chain_ik_solver/`** (new): standalone chain IK solver crate with curvature redistribution, target containment, smooth config hot-reload, and integration tests.
- **`mods/intimacy/src/oral_addon/`** (new): read-only telemetry probe, sample parser, chain IK adapter, and unit/integration tests. Later deformation phases are intentionally excluded.
- **`mods/intimacy/src/face.rs`**, **`skeleton.rs`**, **`lib.rs`**, and **`Cargo.toml`**: wire the oral addon into the intimacy module and add the Phase 1 solver/tests.
- **`config.toml`** (new, repository root): fail-closed default configuration (`schema = 1`, `enabled = false`, `probe_only = true`) that also serves as the schema fixture for the tests.

The tracked `Cargo.lock` at the repository root remains unchanged. Nested lockfiles are ignored by upstream `.gitignore`; a `Cargo.lock` may appear under `mods/intimacy/` or `crates/chain_ik_solver/` after running Cargo and is intentionally not committed.

### Cargo dependencies added

- `mods/intimacy/Cargo.toml`: path dependency `chain_ik_solver = { path = "../../crates/chain_ik_solver" }`; crates.io `serde = "1"` (with `derive`), `serde_json = "1"`, and `toml = "0.8"`; `windows-sys` feature `Win32_System_LibraryLoader`.
- `crates/chain_ik_solver/Cargo.toml`: `glam = "0.30"`, `serde = "1"` (with `derive`), `toml = "0.8"`.

No other dependency changes are required.

### Build and test

Run from the repository root (Windows x64 MSVC toolchain, Rust edition 2024):

```powershell
cargo test --manifest-path crates/chain_ik_solver/Cargo.toml
cargo test --manifest-path mods/intimacy/Cargo.toml
cargo test
cargo build --release --manifest-path mods/intimacy/Cargo.toml
```

To avoid leaving build output inside the checkout, point Cargo at an external target directory, for example `$env:CARGO_TARGET_DIR = "$env:TEMP\visf-target"`.

The Phase 1 validation run passed:

- `chain_ik_solver`: 10/10 (9 integration tests and 1 doctest).
- `intimacy`: 89/89 unit tests.
- Root `bbc-mods` crate: 1/1 test.
- Release build of `mods/intimacy`: success.

The replay test `oral_probe_replay_keeps_target_and_tip_contained_through_withdrawal` is opt-in for local verification. It skips cleanly unless the environment variable `VISF_ORAL_PROBE_JSON` points to a local `oral_probe.json` telemetry capture; no capture or machine-specific path is stored in the repository.

### Configuration and live reload

The `config.toml` watched at runtime is resolved relative to the build layout (or `VISF_PROBE_INSTANCE_DIR` when provided at build time). The addon polls the file for changes and validates every update, keeping the previous valid configuration on malformed input. The optional external live-tuning web tool is not included here because its browser assets are outside the source-only scope; editing `config.toml` directly is sufficient for Phase 1 tuning.

---

## Current Features (v0.1.11-wip)

- **[EXTREME WIP] Lucia Street Escort, Stripper Pole Dancing & Street Twerk (Lucia, Mandy & Vicki):**
  - > **EXTREME WIP:** This new female-side solicitation, pole dancing, and street-client section is an **early experimental work in progress** — it works end-to-end, but still has animation quirks (such as occasional front-seat clipping in smaller cars and pole moves still being tuned).
  - **Native Stripper Pole Dancing:** Walk up to real stripper poles (including Lucia's apartment pole) for native `CUiPrompt` controls (`[Y / E]` Dance / Next Move, `[X / G]` Strip Top / Strip Naked / Restore, `[B]` Stop) with VI CBBE & jiggle physics.
  - **Street Twerk & Paid Client Pickups:** Press **`T`** (KB) or **`LB + D-Pad Down`** (Controller) outdoors to twerk and attract a male driver. He pulls over, exits, walks up to negotiate (**`$200`** Keep Outfit / **`$350`** Nude via GTA 6's native choice modal), waits for you to board passenger via **`[Y / E]`**, and drives you to a secluded spot (or pull over early via **`[X / G]`** *Tell Client to Park Here*).
  - **Secluded-Spot Car, Hood, Wall & Street Sessions + Real Payout:** Once parked at the secluded spot, start inside the car (**`[X / G]`** Front Seat, **`[B]`** Backseat / Truck Bed) **or** step out of the car so he follows you on foot (`CPedGroup`) for paid **Car Hood / Trunk / Truck Bed / Side**, **Wall**, or open **Street** scenes (`[Y / E]`), crediting real persisted cash (`+$200` / `+$350`) on completion.

- **Playable Lucia Protagonist Support (Including Character-Swapped Mandy & Vicki):**
  - Full playable **Lucia** support with automatic protagonist switching: when playing as Lucia, **Contacts & WhatUp!** unlocks 6 story male contacts (*Dre'Quan, Boobie Ike, Brian Heder, Raul Bautista, Cal Hampton, Real Dimez*), **Fappages** switches to the 10-man Men's Edition, and **Pester** switches to the 12-man roster (with `CONTACT_LUCIA` on the Match screen).
  - Skin-tone-matched `mr1` male NPC genitals (Caucasian, Deep Brown/Black, Olive/Latino, Fair/Asian) with 6-bone erection posing, 42-slot full strip, male-to-female cunnilingus/facesitting/69 oral tracking, **5 new Lucia packs (46 positions → 135 total across 14 packs)**, all **15 safehouses** + multi-floor arrival, true native `REL_PLAYER_ALLY` + `CPedGroup` companion AI, and automatic Character-Swapped **Mandy** (`0x1EE1_EFB2` / `0x768F_20FB`) & **Vicki** (`0x0D0F_4C0D` / stage chest) anatomy detection.

- **Customizable KB+M & Controller Keybinds (`intimacy-keys.ini`):**
  - Full live hot-reloading keybinds (~1.5s) editable in **`intimacy-keys.ini`**, inside **Pause Menu → Mod Settings → Intimacy** (organized into **`INTIMACY`**, **`CONTROLLER KEYBINDS`**, and **`KEYBOARD & MOUSE KEYBINDS`** sections), or via **BBC Mod Manager v0.3.20+** (live key/combo/mouse/wheel/controller capture + 1-click presets: `Default`, `TKL / 60%`, `VODKA-Safe`, `VODKA + TKL`, and standard/swapped controller modifiers).
  - Supports single keys, 2-input KB+M combos (`Ctrl+E`, `Alt+WheelUp`), mouse buttons (`LMB`/`RMB`/`MMB`/`Mouse4`/`Mouse5`), scroll wheel (`WheelUp`/`WheelDown`), optional `kb_move_mod` hold-to-move/rotate, and arbitrary 2-button controller combos (`LB+Y`, `LT+X`, `L3+Y`, plus PlayStation aliases).
  - **Device-Aware Native `CUiPrompt` Keycap Icons & Flag 13 Coexistence:** Reads your active `bindings.ini` (VODKA) / `controls.ini` (LARP) so crib prompts render real native keycap icons (`(Ctrl) (E)`, `(Ctrl) (R)`, `(F)`, `(Space)`) with zero fake bracket text, live-switching between KB+M keycaps and controller icons as you switch devices, plus native in-scene gameplay control lock (`CControlMgr::UpdateIdleCheck`).

- **Native Paired Animation Engine (`mods/intimacy`):**
  - Live runtime skeleton pose driver (`crSkeleton::PoseAndUpdateFused`), smooth cross-fade stage transitions, playback speed control, and live actor alignment nudging.
  - Real-time 3D spring-damper **breast & booty jiggle physics** (`SEC_L/R_Full_Breast`, `MH_L/R_Butt`, `BM_pelvisRear`) and **male genital rig posing** (`MH_C_PenisBase..Tip`).
  - Dynamic **FaceEngine facial expressions** (eye-gaze, eyelids, mouth/jaw, oral mouth-lock) and **native GTA 6 VOFX voice audio**.
  - **Scene Orbit & POV Camera** (`Game`, `Free Orbit`, `Jason POV`, `Partner POV`, `Cinematic Close-Up`) with non-invasive raw mouse sharing (compatible with both LARP and VODKA's aiming thread).
  - **Whole-Scene Positioning & Clean HUD:** Move, lift, and rotate both actors together cleanly out of furniture/walls on controller (`RB` + sticks/D-Pad) or keyboard (`Numpad`), automatic `WorldProbe` floor/wall boundary clearance & lying-stage floor lift, stabilized SMH/SecMo hair physics, plus a **Scene Status Notifications** toggle in **Mod Settings → Intimacy** for a clean HUD.
  - **Atomic outfit stripping & restoration** — strips actors cleanly for scenes and restores every worn piece atomically on exit.
  - **14 Included Drop-In `.panim` Animation Packs (135 Positions):**
    - `lucia_pleasure_bed` — 14 female-pleasure bed positions (Kiss & Breast Caress, Clit/Nipple Foreplay, Fingering, Cunnilingus, Facesitting, Cowgirl, Missionary, Spooning, Carry)
    - `lucia_femdom_riding` — 12 femdom & riding bed positions (Facesitting series, Dominant 69, Femdom Cowgirl, Reverse Cowgirl, Amazon)
    - `lucia_furniture_pleasure` — 8 couch & chair pleasure positions (Couch Cunnilingus, Femdom Riding, Reverse Cowgirl, Chair Lap Riding)
    - `lucia_table_pleasure` — 6 table & counter pleasure positions (Table Cunnilingus, Tabletop Riding & Penetration)
    - `lucia_wall_pleasure` — 6 wall pleasure positions (Pinned Carry, Wall Cunnilingus, Wall Penetration)
    - `mandy_bedroom_core` — 11 positions (Standing Kiss & Foreplay, Kneeling Oral, Missionary Slow/Fast, Mating Press, Cowgirl, Reverse Cowgirl, Doggystyle Slow/Fast, Spooning, Standing Face-to-Face)
    - `billyy_extended` — 8 extended positions (Lotus, Side-by-Side, Prone, Standing From Behind, 69, Laying Oral, Cunnilingus, Amazon)
    - `crib_bed_extra` — 10 bed & pickup truck bed positions (Bed Edge Foreplay/Oral/Penetration, Cunnilingus, 69, Titjob, Missionary, Bedtime Mating)
    - `crib_couch` — 10 couch & sofa positions (Sofa Oral, Cowgirl Slow/Fast, Reverse Cowgirl, Leg-Up Ride, Couch From Behind, Sitting, Sideways, Lap Ride)
    - `crib_chair` — 10 chair positions (Seated Oral, Deepthroat, Kneeling Blowjob, Cowgirl, Lean Back, Squatting Ride, Reverse Cowgirl, Bent Over, Missionary, Lap Cowgirl)
    - `crib_table` — 12 table, counter, car hood & trunk positions (Table Edge Oral/Deepthroat, Bent Over, From Behind, Missionary, Leg Up, Leaning Back, Wheelbarrow, Counter Sex, Tabletop Missionary)
    - `public_wall` — 12 public/alley wall & car side positions (Wall Kneeling Oral, Deepthroat, From Behind, Bent Over, Pinned & Lifted, Carrying Leg Up, Standing Leg Up, Kneeling Behind, Face-to-Face, Pressed From Behind, Seduction)
    - `car_front` — 8 seated front-seat cabin positions (Kneeling Oral, Leaning Oral, Handjob & Lick, Seated Ride, Lap Ride, Cowgirl, Lean Back Ride, Reverse CG)
    - `car_rear` — 8 seated backseat bench positions (Oral, Kneeling Oral, Cowgirl, Low Lap Ride, Lean Back Ride, Sitting Close, Sideways, Bench Ride)
- **Real Crib Furniture, Public Walls & Parked Car Sex (All Following Companions):**
  - **Crib Furniture:** Walk up to real beds, couches, chairs, tables, or kitchen counters inside safehouses with any following companion (Mandy, Fappages escorts, or Pester dates) to get native **`Use Bed / Couch / Chair / Table / Counter with <Name>`** prompts (`[Y / E]`), validated via `CObjectPool` + `CBuildingPool` + `WorldProbe`.
  - **Public & Alley Walls:** Press up against any real vertical wall anywhere in Leonida with a following companion for **`Use Wall with <Name>`** (`[Y / E]`).
  - **Parked Car Sex & Open Pickup Truck Beds:** Stop completely in any parked car with your companion for **`[X / G]` Use Front Seat** and **`[B]` Use Backseat** (sedans/SUVs/vans) or **`[B]` Use Truck Bed** (open-bed pickup trucks, using full Bed poses right on top of the truck bed) — keeping **`[Y]`** 100% free to enter/exit vehicles. On foot beside a parked vehicle, press **`[X / G]`** for **`Use Car Hood`**, **`Use Car Trunk`**, **`Use Truck Bed`**, or **`Use Car Side`**.
- **Pester — Native GTA 6 Dating App / Tinder Parody (Free-Roam as Jason):**
  - Injects a native **`Pester`** app tile (with custom glossy coral/pink Tinder-flame icon) & home screen banner onto Jason's smartphone alongside **Fappages** and **WhatUp!**, using GTA 6's actual `app_dating` (`UiDatingApp`) DataModel and screens.
  - Swipe through **20 curated Vice City women** (17 diverse Gym & Workout women + 3 Ocean Beach bikini women — *Valeria, Imani, Kira, Chloe, Brianna, Camila, Bailey, Kat, Andy, Priya, Mei, Elena, Nia, Sofia, Gabriela, Skylar, Tasha, Zoe, Monique, Aanya*) with custom photorealistic `512×1024` Vice City profile photos, bios, and real Vice City pickup locations (*Ajax Gym, Venus Fitness, Zenith Gym, Dynamix Fitness, Ocean Beach*).
  - **Dislike** loops seamlessly through all 20 profiles without ever removing anyone (so a misclick never loses a match); **Like** opens GTA 6's native **"IT'S A MATCH!"** screen (`SCRN_App_Dating_Match`) with Jason's avatar alongside her photo and a native **`Message <Name> on WhatUp!`** prompt.
  - **Free (`$0`) WhatUp! meetup handoff** dispatches her real in-game 3D ped (`model_key` + gym/beach `outfit_id`) to meet at her Vice City gym/beach or walk right up to Jason's crib, complete with skin-tone-matched nipples, areolas, and whitelisted `FEM_GENITALS`.
- **Fappages — Native Smartphone Backpages Parody App (Free-Roam as Jason):**
  - Injects a native **`Fappages`** app tile (with custom neon magenta/violet `"FP"` + heart icon) & banner onto Jason's smartphone home screen with full keyboard, mouse, and controller support.
  - Browse **10 Vice City escorts** (*Pricilla Pace, MonaLi$a, Vicki, Lexi, Zaria, Vanessa, Jada, Malena, Nicole, Serena*) with native in-game portraits, classifieds listings, and a native **`Text <Name> to Book ($...)`** prompt that opens a real **WhatUp!** booking chat.
  - Escorts walk up to Jason's crib (or meet at their club for pickup), feature skin-tone-matched nipples, areolas, and female genitals, and deduct their listed rate from Jason's real cash wallet when sent home.
- **Mandy — *Pipework* (`COM_KBOS_NEIGHB`) Mission Hook:**
  - Offers a native in-game choice modal to stay with Mandy after fixing her sink instead of Jason rejecting her, then hands control back cleanly to the mission when finished.
- **Mandy — Native Smartphone Contacts & WhatUp! Bootycall (Post-Pipework Free-Roam):**
  - Automatically unlocks after completing *Pipework* (`COM_KBOS_NEIGHB`) while playing as Jason (stays hidden on pre-Pipework saves).
  - Injects **Mandy** natively into Jason's **Contacts** and **WhatUp!** apps with stock `CONTACT_MANDY` avatar, native typing indicator, reply, and `Text_Alert` chime.
  - **Mode A (Away From Home):** Spawns Mandy outside her Key Lento house with a GPS route; drive over to pick her up — she joins Jason's native `CPedGroup` companion AI, boards and rides in vehicles naturally, and follows you home.
  - **Mode B (At Jason's Crib):** Mandy walks right up the stairs to your deck/house in ~5 seconds via native navmesh.
  - **Native Safehouse Prompts:** On foot at any safehouse near Mandy (or any Pester / Fappages companion), press the displayed native prompt key/button (e.g. **`F` / `E` / `Y`** for *Spend Time With <Name>*, **`B` / `MOUSE3` / `X`** for *Send <Name> Home* — respects any custom `controls.ini`, Xbox, or DualSense layout automatically). Prompts hide inside vehicles so `F`/`Y` exits cars cleanly.

---

## One-Time Texture Patches (1-Click — Zero Game Files Redistributed)

Both texture patches modify **only** specific unused/target chunks inside your own local GTA 6 files, automatically save a `.bbc-orig` backup, and can be restored to 100% stock in 1 click at any time.

### 1. Pester & Fappages UI Art Patch (20 AI Profile Portraits + Custom Phone App Icons)
- Stock GTA 6 `data\ttdb\ui\ttdb_ui.ttpf` does not ship Pester's 20 custom AI profile portraits or the custom circular Pester (flame) and Fappages (`"FP"`) home screen icons.
- Run **`Pester-UI-Patcher.exe`** (from **[Releases](../../releases)**) — **or** inside **[BBC Mod Manager](https://github.com/fxceless/bbc-mods/releases)** (`v0.3.16+`), open **Mods → VISF (VI Sex Framework — WIP)** and click **Apply Pester & Fappages UI Art Patch**:
  1. Close GTA 6 / VODKA / LARP first.
  2. Click **Apply** (takes ~0.4 seconds).
  3. Backs up your original file to `data\ttdb\ui\ttdb_ui.ttpf.bbc-orig`, patches **only** 22 unused slots (20 unused collectible card-back slots + `APP_ICON_CRYPTO` + `APP_ICON_GROUP_MESSENGER`), and verifies the patched output. Click **Restore** anytime to go back to 100% stock.
- *Without this patch, Pester and Fappages still function without crashing, but show stock placeholder card-backs and unused stock app icons.*

### 2. Mandy Complete Body Setup (Areolas + Nipples + Skin-Tone-Matched Vagina — Required for BOTH VISF & VICBBE)
1. **Skin-Tone-Matched Vagina & Nipples (Automatic in BOTH VISF & VICBBE — No Extra Step Required):**
   - Both **VISF** and **VICBBE** standalone automatically stream, whitelist, and equip Mandy's exact **skin-tone-matched `fr1` vagina (`0x1EE1_EFB2`, lower diffuse `0x02c1b0930d8c1f3f`, byte-for-byte match to Mandy's `bodylowers`)** and **Mandy-tone nipples (`0x768F_20FB`)** at runtime.
2. **Matching Rosy-Tan Chest Areolas (1-Click Patcher — Required Once for BOTH VISF & VICBBE):**
   - Stock GTA 6 ships Mandy's chest diffuse texture (`#988` inside `data\ttdb\peds\ttdb_peds_1_3.ttpf`) with smooth, unpainted skin over the chest area.
   - Run **`Mandy-Areola-Patcher.exe`** (from **[Releases](../../releases)**) — **or** click **Apply Mandy Areola Patch** on the VISF tab inside **BBC Mod Manager** (backs up `ttdb_peds_1_3.ttpf.bbc-orig`, takes ~2 seconds, 1-click Restore anytime). Apply it once and **both** VISF and **[VICBBE](https://github.com/fxceless/VICBBE)** automatically use it.

---

## Installation

### Option 1: Via BBC Mod Manager (Recommended)

1. Download **`BBC-Mod-Manager.exe`** (`v0.3.16+`) from **[fxceless/bbc-mods Releases](https://github.com/fxceless/bbc-mods/releases)**.
2. In Step 1, pick **VODKA** or **LARP** (BBC Mod Manager auto-detects both and lets you switch in 1 click) and click **Install** — this installs the universal DLL loader, VISF, and both `.panim` animation packs into the exact layout for VODKA or LARP automatically.
3. Open the **Mods** tab → **VISF (VI Sex Framework — WIP)** → turn on **Intimacy Framework**, then click **Apply Pester & Fappages UI Art Patch** and **Apply Mandy Areola Patch** right on the same tab (auto-detects your GTA 6 folder from `launcher-config.json` on VODKA or `game-dir.txt` on LARP).
4. Click **Play** (or **Open VODKA** on VODKA to launch `vodka-launcher.exe`).

### Option 2: Standalone Manual Install (VISF Only — Zero Other Mods)

1. Download **`VISF-v0.1.11-wip.zip`**, **`Pester-UI-Patcher.exe`**, and **`Mandy-Areola-Patcher.exe`** from **[VISF Releases](../../releases)**.
2. Extract **`VISF-v0.1.11-wip.zip`** into your compatibility layer folder:
   - **VODKA (flat layout):** place `xinput1_4.dll` and `bbc_mods.dll` next to `vodka.exe` in your VODKA root folder, and keep `mods\intimacy\packs\...` in the VODKA root folder (or use **BBC Mod Manager** to install automatically).
   - **LARP:** extract directly into your LARP root folder (`bin\xinput1_4.dll`, `bin\bbc_mods.dll`, `mods\intimacy\packs\...` — never replaces `bin\larp.exe`).
3. Run **`Pester-UI-Patcher.exe`** once (for Pester's 20 AI portraits + custom Pester & Fappages phone icons) and **`Mandy-Areola-Patcher.exe`** once (for Mandy's matching chest areolas).
4. Launch GTA 6, open **Pause Menu → Mod Settings → Intimacy**, and toggle **Intimacy Framework** ON (or set `intimacy.enabled=1` in `mods.ini`).

---

## In-Game Controls (Fully Customizable via `intimacy-keys.ini`, Pause Menu & BBC Mod Manager)

| Action | Keyboard | Controller |
| --- | --- | --- |
| **[EXTREME WIP]** Lucia Street Twerk (Attract Client) | `T` (on foot as Lucia/Mandy/Vicki) | `LB + D-Pad Down` |
| **[EXTREME WIP]** Stripper Pole / Street Client Prompts | Native `CUiPrompt` (`E` / `G` / `B`) | Native `CUiPrompt` (`Y` / `X` / `B`) |
| Open Pester / Fappages / WhatUp! | Phone controls (`Up` → select tile) | Phone controls (`D-Pad Up` → select tile) |
| Pester Swipe (Like / Dislike / Back) | Native on-screen hotkeys (`Enter` / `Backspace` / arrows) | Native on-screen buttons (`A` / `X` / `B`) |
| Start with Partner at Safehouse / Crib Furniture / Public Wall | Prompt key (`E` / `F` per `controls.ini`) | `Y` (on foot near partner/furniture/wall) |
| Parked Car — Front Seat / Hood / Trunk / Truck Bed / Side | Prompt key (`G` / `B` per `controls.ini`) | `X` (inside parked car or beside exterior) |
| Parked Car — Backseat / Open Pickup Truck Bed | Prompt key (`R` / `B` per `controls.ini`) | `B` (inside parked car — keeps `Y` free to exit) |
| Send Partner Home | Prompt key (`G` / `B` per `controls.ini`) | `X` (on foot at safehouse away from furniture) |
| Accept Mandy after *Pipework* Sink | Native Choice Modal / `F7` | Native Choice Modal |
| Quick Replay Trigger (nearby partner/NPC) | `F8` | `LB + D-Pad Up` |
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

## Honest Limitations (Current WIP Build)

- **One-time UI Art Patch required for custom Pester photos & phone icons:** Because VISF never redistributes copyrighted game archives, you must run **`Pester-UI-Patcher.exe`** (or click **Apply Pester & Fappages UI Art Patch** in BBC Mod Manager) once to patch your local `data\ttdb\ui\ttdb_ui.ttpf`. Without it, both apps still work functionally without crashing, but show stock unused icons and stock card-back placeholders instead of the 20 AI portraits and custom icons.
- **Free-roam Jason & Lucia (hidden during missions):** Pester, Fappages, and Contacts/WhatUp! companions automatically switch rosters between Jason (women) and Lucia (men) during free-roam and stay hidden during active missions. Lucia's Men's Edition Fappages/Pester currently reuse GTA 6's built-in contact/UI portrait slots while Jason's 20 Pester portraits use `Pester-UI-Patcher.exe`.
- **No savegame persistence for Pester matches:** Match history and swipe deck position reset on game restart / save reload by design so VISF never mutates or risks corrupting your save files.
- **Shared intimate audio & text-only WhatUp! scheduling:** Pester dates spawn their real in-game GTA 6 3D gym/beach ped models & outfits with skin-tone-matched nipples, areolas, and genitals, while in-scene moans use VISF's shared native VOFX voice pool and WhatUp! meetups use text-only replies (no custom voice-acted phone calls).
- **One active companion at a time:** Only one Pester, Fappages, or Mandy companion is active at a time; send your current partner home (or start a new chat) to switch.
- **EXTREME WIP — Lucia Street Escort / Stripper Pole / Twerk:** Newly added experimental feature — works end-to-end (pole dance, street twerk, client pull-up, negotiation, passenger ride, secluded car/hood/wall/street scenes, and real Wallet payout), but smaller cars can still clip in front-seat positions and several animations are still being refined. (If using **VI OBody** alongside VISF on controller, both default to `LB + D-Pad Down` — rebind OBody under **Mod Settings → OBody: NPC Switcher**.)
- **WIP multi-mod compatibility:** Running other gameplay mods simultaneously with VISF may occasionally cause conflicts — disable other mods in **Pause Menu → Mod Settings** if you hit unexpected behavior.

---

## Custom Animation Packs

See [`tools/intimacy/README.md`](tools/intimacy/README.md) for converting Blender `.glb` or paired animation packs into drop-in `.panim` files under `mods/intimacy/packs/<pack_id>/`.

---

## Roadmap (Planned Future Updates)

- Additional partners, custom Lucia-edition AI Pester portraits, and same-sex/expanded pairings
- Expanded phone conversations, hangout locations, and safehouse spots
- More animation packs, stages, and customization options
- Tighter active-mission detection and compatibility polish with other BBC mods

---

## License

Licensed under **GPL-3.0-or-later** ([`LICENSE`](LICENSE)). Contains zero copyrighted game files, textures, or executables.
