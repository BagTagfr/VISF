# VISF Changelog

## v0.1.11-wip (2026-12-15)
- **NEW (EXTREME WIP) — Lucia Street Escort, Stripper Pole Dancing & Street Twerk (Lucia, Mandy & Vicki):**
  - **Stripper Pole Dancing (EXTREME WIP):** Walk up to a real stripper pole (e.g., Lucia's Crosstown apartment pole `nm16_apt1b_lounge_pole_tidy` or strip-club poles) as Lucia / Mandy / Vicki to get native `CUiPrompt` controls (**`[Y / E]`** Dance on Pole / Next Move, **`[X / G]`** Strip Top → Strip Naked → Restore Outfit, **`[B]`** Stop Dancing) with VI CBBE & breast/butt jiggle.
  - **Street Twerk & Paid Client Pickups (EXTREME WIP):** Press **`T`** (Keyboard) or **`LB + D-Pad Down`** (Controller — *note: if VI OBody is also installed, you can rebind OBody's controller combo in Mod Settings*) outdoors near a road to twerk and attract a passing male client (or spawn a persistent client when traffic is empty). He pulls over, exits, walks up face-to-face for a native rate negotiation modal (**`$200`** Keep Outfit / **`$350`** Nude / Wave Off), walks back to his driver seat, waits for you to board via **`[Y / E]`** (*Get In Passenger Seat* — zero carjacking via native Taxi/RydeMe passenger flags), and drives you to a quiet secluded spot (or pull over anytime via **`[X / G]`** *Tell Client to Park Here*).
  - **Secluded-Spot Car & Street Paid Sessions (EXTREME WIP):** Once parked at the secluded spot, either stay in the car (**`[X / G]`** *Front Seat with Client*, **`[B]`** *Backseat / Truck Bed with Client*) **OR** step out of the car so the client exits and follows you on foot (`CPedGroup`) to start a paid scene on the **Car Hood / Car Trunk / Truck Bed / Car Side**, against a **Wall**, or anywhere on the **Street** (**`[Y / E]`**). Finishing credits real persisted cash (`+$200` / `+$350` via `CInventory::AddItemAutoResolve` + native HUD cash refresh) and sends the client cruising away.
  - **Direct `CPed::Destroy` & `CVehicle::Destroy` Protection + Car Interior Clearance Improvements:** Detoured `CPed::Destroy` (`0x14124D700`) and `CVehicle::Destroy` (`0x142363D20`) so ambient traffic clients never despawn mid-scene, and added real downward `WorldProbe` roof + sloped-windshield clearance clamping to `CarFront` / `CarRear`.
  - *EXTREME WIP caveats:* Smaller cars can still show minor front-seat animation clipping depending on cabin size, and some pole/street animation transitions are still being polished in follow-up updates.

## v0.1.10-wip (2026-12-14)
- **Fixed Ambient / Nudist-Beach Scenario NPCs Despawning Mid-Scene (Fixes [#9](https://github.com/fxceless/VISF/issues/9)):**
  - Detoured GTA 6's `CanPedBeDeleted` (`0x1450C1070`) and `CEntity::QueueDestroy` (`0x1409EA7E0`) to protect active non-player VISF scene and choice-modal partners from `CPedPopulation` / scenario-point recycling when tasks are cleared on start, without leaking permanent mission-entity slots (protection automatically clears on scene exit/unlock).
  - Preserved native `SLOT_FEMALE_GENITALS` on already-nude ambient beach women instead of stacking a duplicate genital mesh on top.

## v0.1.9-wip (2026-12-14)
- **NEW — Playable Lucia Protagonist Support (Role-Decoupled VISF Core & Male NPC Anatomy):**
  - Full playable **Lucia** support (alongside **Jason** — Jason's Mandy, Fappages, and Pester flows remain 100% intact): when playing as Lucia with a male partner, VISF maps `actor0 = Male NPC (mr1)` and `actor1 = Lucia (fr1)` so all **135 paired positions** work seamlessly with Lucia's breast/butt jiggle physics, live **VI CBBE** body presets, `lucia_01`/`lucia_02` VOFX moans, and protagonist-aware camera/POV/modal/nudge labels.
  - **Skin-Tone-Matched Male NPC Genitals & 42-Slot Strip:** Expands scene stripping from 27 → VI CBBE's verified **42-slot `FULL_NAKED_STRIP`** and automatically streams, pins (`flags = 0x22`), whitelists (`0x92f4b557`), and equips skin-tone-matched `mr1` male genitals (`cs_naked_john` Caucasian, `cs_boobie_ike` Deep Brown/Black, `cs_omar_dawoud` Olive/Latino, `cs_bert` Fair/Asian) with full 6-bone erection posing (`MH_C_PenisBase..Tip`) and clean exit restoration.
  - **Character-Swapped Mandy & Vicki Support on Lucia:** Detects Character-Swapped **Mandy** (`bodyuppers 0x806B_7D17` / `bodylowers 0x2D33_8191`) and **Vicki** (`bodyuppers 0x0E90_6361` / `bodylowers 0x322B_75C7`) on Lucia's model and automatically equips Mandy's exact skin-tone-matched vagina (`0x1EE1_EFB2`) + nipples (`0x768F_20FB`) or Vicki's tanned vagina (`0x0D0F_4C0D`) + chest overlays instead of falling back to Lucia's default genitals.
- **NEW — Lucia's Native Smartphone Apps (Story Contacts, Fappages Men's Edition & Pester Men's Roster):**
  - **6 Story Contacts in Lucia's Native Contacts & WhatUp!:** Injects **Dre'Quan**, **Boobie Ike**, **Brian Heder**, **Raul Bautista**, **Cal Hampton**, and **Real Dimez** natively into Lucia's phone with character banter, Mode A GPS pickup / Mode B safehouse walk-up, and clean roster/companion swap when switching between Jason and Lucia.
  - **Fappages Men's Edition (10 Bookable Male Escorts)** & **Pester Men's Edition (12 Free Vice City Male Dates):** Automatically switches Fappages and Pester to male rosters when playing as Lucia (with `TEX_CONTACT_LUCIA` on Pester's native Match screen), complete with skin-tone-matched male genitals and real Vice City pickup spots.
- **NEW — Male-to-Female Oral & 5 New Lucia Animation Packs (46 New Positions → 135 Positions Across 14 Packs):**
  - Added backwards-compatible `oral_role` (`none` / `female_to_male` / `male_to_female` / `mutual_69`) driving live male head/jaw/tongue tracking toward `FR1_VAGINA_IN_PELVIS` during cunnilingus, facesitting, and 69.
  - Bundled 5 new female-oriented packs (prioritized first when playing as Lucia, also usable by Jason): **`lucia_pleasure_bed`** (14), **`lucia_femdom_riding`** (12), **`lucia_furniture_pleasure`** (8), **`lucia_table_pleasure`** (6), and **`lucia_wall_pleasure`** (6) — all calibrated and aligned for beds, couches, chairs, tables, counters, and walls.
- **NEW — All 15 Safehouses, Multi-Floor Interior Arrival & True Native Companion AI:**
  - Expanded Mode B safehouse walk-up coverage to all **15 verified GTA 6 safehouse zones** (including multi-floor apartments with live foyer/elevator door detection) and added `WorldProbe` floor-snapping on Mode A pickups.
  - Upgraded companion AI to GTA 6's native **`REL_PLAYER_ALLY`** (`0xA448_EF1C`), **`PED_CONFIG_FLAG_PLAYER_ALLY_COMPANION`** (`222`), and **`SET_BLOCKING_OF_NON_TEMPORARY_EVENTS`** (`RVA_SET_PED_EVENT_BLOCKING`) alongside `CPedGroup` so companions never flee, pull out phones, or wander off between scenes.
- **Live-verified in-game** on **VODKA** (`67/67` unit tests passing; verified Lucia + Character-Swapped Mandy, Fappages Men's Edition, Pester Men's Edition, Contacts/WhatUp!, all 5 new Lucia packs, male-to-female cunnilingus/facesitting/69 tracking, skin-tone male genitals, Mandy's `0x1EE1_EFB2` swapped vagina + `0x768F_20FB` nipples, and native `REL_PLAYER_ALLY` companion retention).

## v0.1.8-wip (2026-12-13)
- **NEW — Customizable KB+M & Controller Keybinds (`intimacy-keys.ini` + Pause Menu Sections):**
  - Full hot-reloading keybind system (`intimacy-keys.ini`, ~1.5s live reload) with 4 keyboard presets (`Default`, `TKL / 60%`, `VODKA-Safe`, `VODKA + TKL`), standard/swapped controller modifier presets (`LB Actions / RB Move` vs `RB Actions / LB Move`), and per-action rebinding directly inside **Pause Menu → Mod Settings → Intimacy** (now organized into dedicated **`INTIMACY`**, **`CONTROLLER KEYBINDS`**, and **`KEYBOARD & MOUSE KEYBINDS`** sections).
  - Supports single keys, 2-input KB+M combos (`Ctrl+E`, `Alt+WheelUp`, etc.), mouse buttons (`LMB`, `RMB`, `MMB`, `Mouse4`, `Mouse5`), scroll wheel (`WheelUp`, `WheelDown`), optional `kb_move_mod` hold-to-move/rotate, and arbitrary 2-button controller combos (`LB+Y`, `LT+X`, `L3+Y`, etc.; PlayStation aliases `L1`/`R1`/`Cross`/`Triangle` also parse).
- **NEW — Native `CUiPrompt` Device-Aware Keycaps & Flag 13 Coexistence:**
  - Parses your active `bindings.ini` (VODKA) / `controls.ini` (LARP) at runtime so crib prompts (**`Spend Time With <Name>`** / **`Send <Name> Home`**) render genuine native GTA 6 keycap icons (e.g. **`(Ctrl) (E)`**, **`(Ctrl) (R)`**, or **`(F)`** / **`(Space)`**) with zero fake bracket text, automatically switching live between KB+M keycaps and controller button icons as you switch devices.
  - Uses GTA 6's native `FLAG_ALLOW_CONCURRENT_MODES` (bit 13) + `CUiPrompt+0xC7A` slot masks (`1`/`2`) so simultaneous crib prompts sharing a modifier (e.g. `LB+Y` + `LB+X` or `Ctrl+E` + `Ctrl+R`) coexist cleanly while evicting conflicting vanilla prompts.
- **NEW — In-Scene Gameplay Control Lock & Active-Device Crib Modifier Guard:**
  - Hooks `CControlMgr::UpdateIdleCheck()` to cleanly suppress conflicting gameplay inputs during active scenes (keeping Start/Esc pause always reachable) and selectively suppresses only the active device's crib combo modifiers while near a partner so holding `LB` or `Ctrl` never opens the Weapon Wheel or crouches.

## v0.1.7-wip (2026-12-13)
- **NEW — Real Crib Furniture Interactions (Beds, Couches, Chairs, Tables & Kitchen Counters):**
  - Scans GTA 6's live visible `CObjectPool` (`0x0ABB_E2E8`) and `CBuildingPool` (`0x0A9E_C938`) against a verified 506-model GTA 6 furniture catalog extracted from `levels.rpf` (`am_*` furniture libraries + `ky_interiors` safehouse MLOs including Jason's Key Lento Safehouse and Mandy's house).
  - Validates exact mattress, seat-cushion, tabletop, and concave kitchen-counter lip surfaces with native synchronous `WorldProbe` raycasts (`0x2084`) and surfaces context-specific native GTA 6 `CUiPrompt`s (**`Use Bed / Couch / Chair / Table / Counter with <Name>`** on `[Y / E]`), temporarily hiding the base standing crib prompts while active.
- **NEW — Public & Alley Walls Anywhere in Leonida (`Use Wall with <Name>`):**
  - Detects real vertical walls anywhere in Leonida (alleys, building exteriors, interiors) with a following companion using a 5-ray vertical (knee/waist/chest) + lateral (`±0.35 m`) `WorldProbe` (`WORLD_PROBE_FLAGS_MAP = 0x4`) geometric plane check + `0.85 m` front clearance check that rejects curbs, fences, railings, poles, and trees.
- **NEW — Parked Car Sex & Open Pickup Truck Beds (`Use Front Seat / Backseat / Truck Bed / Car Hood / Car Trunk / Car Side with <Name>`):**
  - **Inside Parked Cars:** Detects stationary vehicles (`CVehiclePool` `0x0ABB_E8C8`, `ped_current_vehicle`, `< 0.35 m/s` for `>= 350 ms`) and binds **`[X / G]`** (**`Use Front Seat`**) and **`[B]`** (**`Use Backseat`** / **`Use Truck Bed`**) so **`[Y]`** always enters/exits vehicles cleanly with zero conflict.
  - **Real Seat Count & Open Pickup Truck Beds:** Reads real `CVehicle::GetNumSeats` (`0x1450E1770`) and probes rear vehicle decks via dual downward `WorldProbe` rays to automatically detect open roofless pickup truck beds — placing couples right on top of the pickup bed (`Use Truck Bed with <Name>` using full Bed animations) from inside the cab OR on foot at the rear tailgate, while sedans/SUVs/vans use `Use Backseat with <Name>` and 2-seat coupes offer Front Seat only.
  - **100%-Seated Car Cabin Posture Calibration:** Added an automated FK posture gate forbidding standing animations in `car_front` / `car_rear` and rigidly normalized every car-seat stage so Jason's pelvis sits flush on top of the front passenger seat cushion (zero steering wheel / roof / cushion clipping) and freezes the parked `CVehicle` for the duration of the scene.
  - **Exterior Parked Cars:** Casts horizontal inward `WorldProbe` rays at waist/hood-lip height to hit the actual metal door, hood, and trunk panels (bypassing mirror/bumper OBB overhang) for flush leaning contact on `Car Hood`, `Car Trunk`, and `Car Side`.
- **NEW — 7 New Drop-In `.panim` Packs (70 New Positions → 89 Positions Across 9 Packs Total):**
  - `crib_bed_extra` (10), `crib_couch` (10, with distributed neck/head oral retargeting), `crib_chair` (10), `crib_table` (12), `public_wall` (12), `car_front` (8 seated), `car_rear` (8 seated).
- **Safe Separated Exits & Companion Follow Stability:**
  - Computes grounded, mutually separated exit spots (`>= 0.90 m` clear of walls/cars/furniture and `>= 0.85 m` apart) restored BEFORE re-enabling ped collision on exit, clears stale free-roam AI movement/climb tasks safely at `tid == 0`, waits for `EntityCmd::Unlock` before re-joining `CPedGroup`, and self-heals group membership if dropped.
  - Guarded `HideNearby` prop hiding strictly to Pipework's Mandy sink scene so crib furniture and vehicles are never hidden.
- **Live-verified in-game** on **VODKA** across all companions (Mandy, Fappages escorts, Pester dates): Crib Bed/Couch/Chair/Table/Counter, Public Walls, Car Front Seat, Car Backseat, Pickup Truck Bed, Car Side, Car Hood/Trunk, and clean separated exits.

## v0.1.6-wip (2026-12-12)
- **NEW — Pester (Native GTA 6 Dating App / Tinder Parody, `app_dating` / `UiDatingApp`):**
  - Injects a native **`Pester`** app tile & home screen banner (`Pester`) onto Jason's smartphone home screen alongside **Fappages** (`app_news`) and **Mandy Bootycall** (`WhatUp!`), with full keyboard, mouse, and controller support and zero savegame mutation.
  - Features a curated roster of **20 Vice City women** (17 diverse Vice City Gym & Workout women + 3 Ocean Beach bikini women — *Valeria, Imani, Kira, Chloe, Brianna, Camila, Bailey, Kat, Andy, Priya, Mei, Elena, Nia, Sofia, Gabriela, Skylar, Tasha, Zoe, Monique, Aanya*) with custom photorealistic `512×1024` Vice City profile portraits, bios, gym/beach occupations, and verified real Vice City pickup locations (*Ajax Gym, Venus Fitness, Zenith Gym, Dynamix Fitness, Ocean Beach*).
  - Native swipe deck (`SCRN_App_Dating_Main`): pressing **Dislike** keeps everyone in the roster and loops smoothly around (`(cur + 1) % 20`) so a misclick never loses anyone; pressing **Like** transitions natively via `to_dating_app_match` (`0x2540_5B31`) into GTA 6's **"IT'S A MATCH!"** screen (`SCRN_App_Dating_Match`) displaying Jason's avatar (`CONTACT_JASON`) alongside her photo, with a native **`Message <Name> on WhatUp!`** `CUiPrompt`.
  - Free (`$0`) WhatUp! meetup handoff dispatches her real 3D in-game ped (`model_key` + gym/beach `outfit_id`) to meet at her Vice City gym/beach or walk up to Jason's crib, complete with exact skin-tone-matched nipples, areolas, and whitelisted `FEM_GENITALS`.
- **NEW — Custom 128×128 Phone Home Screen Icons + 1-Click `Pester-UI-Patcher.exe`:**
  - Replaced stock placeholder home screen icons with custom glossy circular iFruit-style icons for both **Pester** (coral/pink Tinder flame in unused `APP_ICON_CRYPTO` `0x59F8_0CD8_5776_D231` slot) and **Fappages** (neon magenta/violet `"FP"` + heart in unused `APP_ICON_GROUP_MESSENGER` `0x13F9_A5AA_F101_67D0` slot, also used for Fappages listing/article badges).
  - Added pure-Rust **`Pester-UI-Patcher.exe`** (plus 1-click integration in **BBC Mod Manager v0.3.16**): patches ONLY 22 unused dedicated-chunk slots in `data\ttdb\ui\ttdb_ui.ttpf` in ~0.4 seconds with automatic `.bbc-orig` backup and 1-click Restore (zero copyrighted Rockstar files redistributed).
- **Live-verified in-game** on **VODKA** (`36/36 hooks placed`, both custom Pester & Fappages home screen icons rendering cleanly, all 20 AI Pester portraits, native swipe deck with infinite Dislike wrap, Match screen, free WhatUp! handoff, 3D ped arrival, and full safehouse intimacy scene).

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
