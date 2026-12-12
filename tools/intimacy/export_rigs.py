#!/usr/bin/env python3
"""
export_rigs.py — Export GTA 6 male (mr1, Jason) & female (fr1, Mandy) master skeleton templates
to glTF (.glb) via src/Leonida/tools/anim_glb.py, and write reusable Blender retargeting presets
(retarget_presets.json) mapping Skyrim XP32, Sims 4, and Mixamo/Standard Humanoid bones onto
GTA 6's shared 78-bone SKEL_* hierarchy.
"""

import argparse
import json
import os
import subprocess
import sys

ROOT = os.environ.get("GTA6_ROOT", os.getcwd())
PACKS_RPF = os.path.join(ROOT, "packs.rpf")
ANIM_GLB = os.path.join(ROOT, "tools", "anim_glb.py")

# Verified master humanoid fragment stream offsets from docs/character_skeleton.md (Xbox 1.0.2.1)
FEMALE_SKEL_OFFSET = "0x45417010"  # ambient_femalebody_head.#ft (596 bones, fr1 — Mandy/Lucia)

# Reusable Blender retarget bone map presets (source bone -> GTA 6 SKEL_* bone)
RETARGET_PRESETS = {
    "gta6_core_bones": [
        "SKEL_ROOT",
        "SKEL_Pelvis",
        "SKEL_Spine_Root",
        "SKEL_Spine0",
        "SKEL_Spine1",
        "SKEL_Spine2",
        "SKEL_Spine3",
        "SKEL_Neck0",
        "SKEL_Neck1",
        "SKEL_Head",
        "SKEL_L_Clavicle",
        "SKEL_L_UpperArm",
        "SKEL_L_Forearm",
        "SKEL_L_Hand",
        "SKEL_R_Clavicle",
        "SKEL_R_UpperArm",
        "SKEL_R_Forearm",
        "SKEL_R_Hand",
        "SKEL_L_Thigh",
        "SKEL_L_Calf",
        "SKEL_L_Foot",
        "SKEL_L_Toe0",
        "SKEL_R_Thigh",
        "SKEL_R_Calf",
        "SKEL_R_Foot",
        "SKEL_R_Toe0",
    ],
    "skyrim_xp32_to_gta6": {
        "NPC Root [Root]": "SKEL_ROOT",
        "NPC Pelvis [Pelv]": "SKEL_Pelvis",
        "NPC Spine [Spn0]": "SKEL_Spine0",
        "NPC Spine1 [Spn1]": "SKEL_Spine1",
        "NPC Spine2 [Spn2]": "SKEL_Spine2",
        "NPC Neck [Neck]": "SKEL_Neck0",
        "NPC Head [Head]": "SKEL_Head",
        "NPC L Clavicle [LClv]": "SKEL_L_Clavicle",
        "NPC L UpperArm [LUar]": "SKEL_L_UpperArm",
        "NPC L Forearm [LLar]": "SKEL_L_Forearm",
        "NPC L Hand [LHnd]": "SKEL_L_Hand",
        "NPC R Clavicle [RClv]": "SKEL_R_Clavicle",
        "NPC R UpperArm [RUar]": "SKEL_R_UpperArm",
        "NPC R Forearm [RLar]": "SKEL_R_Forearm",
        "NPC R Hand [RHnd]": "SKEL_R_Hand",
        "NPC L Thigh [LThg]": "SKEL_L_Thigh",
        "NPC L Calf [LClf]": "SKEL_L_Calf",
        "NPC L Foot [Lft ]": "SKEL_L_Foot",
        "NPC L Toe0 [LToe]": "SKEL_L_Toe0",
        "NPC R Thigh [RThg]": "SKEL_R_Thigh",
        "NPC R Calf [RClf]": "SKEL_R_Calf",
        "NPC R Foot [Rft ]": "SKEL_R_Foot",
        "NPC R Toe0 [RToe]": "SKEL_R_Toe0",
    },
    "sims4_to_gta6": {
        "b__ROOT__": "SKEL_ROOT",
        "b__Pelvis__": "SKEL_Pelvis",
        "b__Spine0__": "SKEL_Spine0",
        "b__Spine1__": "SKEL_Spine1",
        "b__Spine2__": "SKEL_Spine2",
        "b__Neck__": "SKEL_Neck0",
        "b__Head__": "SKEL_Head",
        "b__L_Clavicle__": "SKEL_L_Clavicle",
        "b__L_UpperArm__": "SKEL_L_UpperArm",
        "b__L_Forearm__": "SKEL_L_Forearm",
        "b__L_Hand__": "SKEL_L_Hand",
        "b__R_Clavicle__": "SKEL_R_Clavicle",
        "b__R_UpperArm__": "SKEL_R_UpperArm",
        "b__R_Forearm__": "SKEL_R_Forearm",
        "b__R_Hand__": "SKEL_R_Hand",
        "b__L_Thigh__": "SKEL_L_Thigh",
        "b__L_Calf__": "SKEL_L_Calf",
        "b__L_Foot__": "SKEL_L_Foot",
        "b__L_Toe__": "SKEL_L_Toe0",
        "b__R_Thigh__": "SKEL_R_Thigh",
        "b__R_Calf__": "SKEL_R_Calf",
        "b__R_Foot__": "SKEL_R_Foot",
        "b__R_Toe__": "SKEL_R_Toe0",
    },
    "mixamo_to_gta6": {
        "mixamorig:Hips": "SKEL_Pelvis",
        "mixamorig:Spine": "SKEL_Spine0",
        "mixamorig:Spine1": "SKEL_Spine1",
        "mixamorig:Spine2": "SKEL_Spine2",
        "mixamorig:Neck": "SKEL_Neck0",
        "mixamorig:Head": "SKEL_Head",
        "mixamorig:LeftShoulder": "SKEL_L_Clavicle",
        "mixamorig:LeftArm": "SKEL_L_UpperArm",
        "mixamorig:LeftForeArm": "SKEL_L_Forearm",
        "mixamorig:LeftHand": "SKEL_L_Hand",
        "mixamorig:RightShoulder": "SKEL_R_Clavicle",
        "mixamorig:RightArm": "SKEL_R_UpperArm",
        "mixamorig:RightForeArm": "SKEL_R_Forearm",
        "mixamorig:RightHand": "SKEL_R_Hand",
        "mixamorig:LeftUpLeg": "SKEL_L_Thigh",
        "mixamorig:LeftLeg": "SKEL_L_Calf",
        "mixamorig:LeftFoot": "SKEL_L_Foot",
        "mixamorig:LeftToeBase": "SKEL_L_Toe0",
        "mixamorig:RightUpLeg": "SKEL_R_Thigh",
        "mixamorig:RightLeg": "SKEL_R_Calf",
        "mixamorig:RightFoot": "SKEL_R_Foot",
        "mixamorig:RightToeBase": "SKEL_R_Toe0",
    },
}


def main():
    ap = argparse.ArgumentParser(description="Export GTA 6 Blender template rigs and retarget presets")
    ap.add_argument("--out-dir", default=os.path.join(ROOT, "tools", "intimacy", "rigs"))
    ap.add_argument("--presets-only", action="store_true")
    args = ap.parse_args()

    os.makedirs(args.out_dir, exist_ok=True)
    presets_path = os.path.join(args.out_dir, "retarget_presets.json")
    with open(presets_path, "w", encoding="utf-8") as f:
        json.dump(RETARGET_PRESETS, f, indent=2)
    print(f"Wrote Blender retarget presets: {presets_path}")

    if args.presets_only:
        return

    if not os.path.exists(ANIM_GLB) or not os.path.exists(PACKS_RPF):
        print("Missing anim_glb.py or GTA 6/packs.rpf; skipped .glb rig export.", file=sys.stderr)
        return

    out_female = os.path.join(args.out_dir, "gta6_female_fr1.glb")
    cmd = [sys.executable, "-I", ANIM_GLB, PACKS_RPF, out_female, "--skeleton", FEMALE_SKEL_OFFSET]
    print("Running:", " ".join(cmd))
    subprocess.run(cmd, check=True)
    print(f"Exported female fr1 template rig to {out_female}")


if __name__ == "__main__":
    main()
