# VISF Changelog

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
