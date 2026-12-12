# GTA 6 Intimacy Framework — Animation Pack Authoring Guide

This toolchain converts paired two-character Blender animations (authored from scratch or retargeted from Skyrim XP32, Sims 4, GTA V, or Mixamo rigs) into compact `.panim` binary files loaded at runtime by `bbc-mods/mods/intimacy`.

## Folder Layout (Drop-in Packs)

Place animation packs in `<launcher_dir>\..\mods\intimacy\packs\<pack_id>\` (or set `BBC_INTIMACY_PACKS=<dir>`):

```text
mods/intimacy/packs/
  mandy_bedroom_core/
    pack.json
    stage0_foreplay.panim
    stage1_position_a.panim
    stage2_position_b.panim
    stage3_position_c.panim
```

## Quick Start (Retargeting a Pack in Blender)

1. Export the GTA 6 template rig and bone-mapping presets once:
   ```powershell
   python tools\intimacy\export_rigs.py
   ```
   This writes `tools\intimacy\rigs\retarget_presets.json` (Skyrim XP32 / Sims 4 / Mixamo -> GTA 6 `SKEL_*`) and exports the `fr1` template rig.
2. In Blender, duplicate the GTA 6 rig into two armatures named `Actor0_Jason` and `Actor1_Mandy` (standing on `Z = 0` relative to the bed anchor).
3. Import your source paired animation (e.g., Skyrim `.hkx` converted to `.fbx`, Sims 4 `.blend`, or GTA V `.ycd` via Sollumz) and retarget onto `Actor0_Jason` and `Actor1_Mandy` using Rokoko Studio Live (free Blender add-on) or Auto-Rig Pro with the bone names from `retarget_presets.json`.
4. Export both armatures + their baked animation to a single `.glb` (glTF 2.0 Binary, with Animations checked).
5. Compile `.glb` -> `.panim`:
   ```powershell
   python tools\intimacy\compile_pack.py --glb my_position.glb --out mods\intimacy\packs\my_pack\stage1.panim --fps 30
   ```
6. Add the stage entry to `pack.json` and test in-game! Use the live alignment nudge controls (`Numpad 4/6/8/2/7/9` or Mod Settings) to fine-tune actor offsets without reopening Blender.

## Generating the Built-in Verification Pack

```powershell
python tools\intimacy\compile_pack.py --generate-sample mods\intimacy\packs
```
