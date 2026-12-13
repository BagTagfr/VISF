#!/usr/bin/env python3
"""
build_furniture_packs.py — Convert curated OStim Standalone furniture HKX packs into
VISF `.panim` packs tagged with `anchor_type` ("couch", "chair", "table", "bed").

Reads directly from `C:\Games\gta 6\downloads\skyrim-packs\` (.zip + extracted .7z) and
reuses the verified Havok retargeting & contact solver from `tools/intimacy/hkx_to_panim.py`.
"""

import argparse
import glob
import json
import os
import sys
import zipfile

INTIMACY_TOOLS = r"C:\Games\gta 6\tools\intimacy"
sys.path.insert(0, INTIMACY_TOOLS)

import hkx_to_panim as H2P
from compile_pack import write_panim

SKYRIM_PACKS = r"C:\Games\gta 6\downloads\skyrim-packs"
EXTRACTED_DIR = os.path.join(SKYRIM_PACKS, "_extracted")


class MultiSourceHkxProvider:
    """Indexes .hkx files across .zip archives and extracted folders by lowercase basename."""

    def __init__(self, zip_paths, dir_paths):
        self.zips = []
        self.entries = {}  # lower_basename -> ("zip", zip_idx, inner_name) | ("file", path)
        for zp in zip_paths:
            if not os.path.isfile(zp):
                raise FileNotFoundError(f"Missing zip archive: {zp}")
            zf = zipfile.ZipFile(zp, "r")
            zidx = len(self.zips)
            self.zips.append(zf)
            for nm in zf.namelist():
                if nm.lower().endswith(".hkx"):
                    bn = os.path.basename(nm).lower()
                    self.entries.setdefault(bn, ("zip", zidx, nm))
        for dp in dir_paths:
            if not os.path.isdir(dp):
                raise FileNotFoundError(f"Missing extracted folder: {dp}")
            for fp in glob.glob(os.path.join(dp, "**", "*.hkx"), recursive=True):
                bn = os.path.basename(fp).lower()
                self.entries.setdefault(bn, ("file", fp))

    def read_hkx(self, filename: str) -> bytes:
        key = filename.lower()
        if key not in self.entries:
            raise FileNotFoundError(f"Missing HKX '{filename}' across indexed sources")
        rec = self.entries[key]
        if rec[0] == "zip":
            return self.zips[rec[1]].read(rec[2])
        with open(rec[1], "rb") as f:
            return f.read()

    def close(self):
        for zf in self.zips:
            zf.close()


def _quat_from_to(a, b):
    a = H2P.v_norm(a)
    b = H2P.v_norm(b)
    d = max(-1.0, min(1.0, H2P.v_dot(a, b)))
    if d > 0.999999:
        return (0.0, 0.0, 0.0, 1.0)
    if d < -0.999999:
        return (0.0, 0.0, 1.0, 0.0)
    c = (a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0])
    return H2P.q_norm((c[0], c[1], c[2], 1.0 + d))


def align_oral_head_to_shaft(actor0: dict, actor1: dict, gta_mr1: dict, gta_fr1: dict, fc: int, off0, bend_deg: float):
    """
    Smoothly retargets actor1's `SKEL_Neck0` (30%) -> `SKEL_Neck1` (40%) -> `SKEL_Head` (remainder)
    on every frame so her face (+Y) aims directly along Jason's penis shaft (-shaft_dir) with natural
    upright head roll (+X). Used for side-turned OStim foreplay/licking clips like `AnubsASofa_1`.
    """
    tracks_by_name = {
        tr["bone_hash"]: tr for tr in actor1["tracks"] if isinstance(tr.get("bone_hash"), str)
    }
    for fi in range(fc):
        f0 = H2P.eval_gta6_fk_frame(actor0, gta_mr1, fi)
        p0, q0 = f0["SKEL_Pelvis"]
        pb, pt = H2P.eval_penis_chain(H2P.v_add(p0, tuple(off0)), q0, bend_deg)
        shaft_dir = H2P.v_norm(H2P.v_sub(pt, pb))
        want_fwd = (-shaft_dir[0], -shaft_dir[1], -shaft_dir[2])

        for parent_name, bone_name, weight in (
            ("SKEL_Spine3", "SKEL_Neck0", 0.30),
            ("SKEL_Neck0",  "SKEL_Neck1", 0.40),
            ("SKEL_Neck1",  "SKEL_Head",  1.00),
        ):
            tr = tracks_by_name.get(bone_name)
            if not tr or not tr.get("rot"):
                continue
            f1 = H2P.eval_gta6_fk_frame(actor1, gta_fr1, fi)
            _, qh_w = f1["SKEL_Head"]
            _, qp_w = f1[parent_name]
            _, qb_w = f1[bone_name]
            cur_fwd = H2P.q_rot(qh_w, (0.0, 1.0, 0.0))
            dq_w = _quat_from_to(cur_fwd, want_fwd)
            if weight >= 0.99:
                new_qh = H2P.q_mul(dq_w, qh_w)
                cur_up = H2P.q_rot(new_qh, (1.0, 0.0, 0.0))
                z_dot = want_fwd[2]
                des_up = H2P.v_norm((-want_fwd[0] * z_dot, -want_fwd[1] * z_dot, 1.0 - want_fwd[2] * z_dot))
                blend_up = H2P.v_norm(H2P.v_add(H2P.v_scale(cur_up, 0.35), H2P.v_scale(des_up, 0.65)))
                dq_roll = _quat_from_to(cur_up, blend_up)
                dq_w = H2P.q_mul(dq_roll, dq_w)
            dq_step = H2P.q_slerp((0.0, 0.0, 0.0, 1.0), dq_w, weight)
            new_qb_w = H2P.q_mul(dq_step, qb_w)
            tr["rot"][fi] = H2P.q_norm(H2P.q_mul(H2P.q_conj(qp_w), new_qb_w))


def build_furniture_pack(
    provider: MultiSourceHkxProvider,
    pack_id: str,
    pack_name: str,
    anchor_type: str,
    stage_specs: list,
    out_packs_dir: str,
    sky_male: dict,
    sky_female: dict,
    gta_mr1: dict,
    gta_fr1: dict,
):
    pack_dir = os.path.join(out_packs_dir, pack_id)
    os.makedirs(pack_dir, exist_ok=True)
    print(f"\n=== Building pack '{pack_id}' (anchor_type='{anchor_type}', {len(stage_specs)} stages) ===")

    stages_manifest = []
    for spec in stage_specs:
        base = spec["anim_base"]
        k0 = f"{base}_0.hkx"
        k1 = f"{base}_1.hkx"
        swap = spec.get("swap_actors", False)
        b_male = provider.read_hkx(k1 if swap else k0)
        b_female = provider.read_hkx(k0 if swap else k1)

        res_m = H2P.retarget_hkx_to_actor_clip(b_male, sky_male, gta_mr1, rig_kind=0)
        res_f = H2P.retarget_hkx_to_actor_clip(b_female, sky_female, gta_fr1, rig_kind=1)

        fc = min(res_m["frame_count"], res_f["frame_count"])
        fps = res_m["fps"]
        for actor in (res_m["actor"], res_f["actor"]):
            for tr in actor["tracks"]:
                if tr.get("rot"):
                    tr["rot"] = tr["rot"][:fc]
                if tr.get("trans"):
                    tr["trans"] = tr["trans"][:fc]

        mode = spec.get("mode", "vaginal")
        # Auto-pick shared grounding (`actor0` vs `actor1` based on whichever actor is lower in the
        # authored Havok clip) so relative vertical height on beds/couches/chairs/tables is NEVER
        # flattened while keeping both actors grounded cleanly on the floor/surface.
        gmode = spec.get("ground", "auto")
        if gmode in ("auto", "both"):
            sf = [0, fc // 2, max(0, fc - 1)]
            sb = ("SKEL_L_Foot", "SKEL_R_Foot", "SKEL_L_Toe0", "SKEL_R_Toe0", "SKEL_L_Calf", "SKEL_R_Calf", "SKEL_Pelvis")
            mz = min(H2P.eval_gta6_fk_frame(res_m["actor"], gta_mr1, fi)[b][0][2] for fi in sf for b in sb if b in H2P.eval_gta6_fk_frame(res_m["actor"], gta_mr1, fi))
            fz = min(H2P.eval_gta6_fk_frame(res_f["actor"], gta_fr1, fi)[b][0][2] for fi in sf for b in sb if b in H2P.eval_gta6_fk_frame(res_f["actor"], gta_fr1, fi))
            gmode = "actor0" if mz <= fz else "actor1"
        off0, off1, bend_deg, align_summary = H2P.solve_stage_alignment(
            res_m["actor"], res_f["actor"], gta_mr1, gta_fr1, fc, mode, gmode
        )
        if spec.get("align_oral_head", False) and mode == "oral":
            align_oral_head_to_shaft(res_m["actor"], res_f["actor"], gta_mr1, gta_fr1, fc, off0, bend_deg)
            off0, off1, bend_deg, align_summary = H2P.solve_stage_alignment(
                res_m["actor"], res_f["actor"], gta_mr1, gta_fr1, fc, mode, gmode
            )

        # For oral stages, verify head->shaft alignment and auto-fix if any stage is turned sideways (< 0.85).
        if mode == "oral":
            f0m = H2P.eval_gta6_fk_frame(res_m["actor"], gta_mr1, fc // 2)
            f1m = H2P.eval_gta6_fk_frame(res_f["actor"], gta_fr1, fc // 2)
            p0m, q0m = f0m["SKEL_Pelvis"]
            h1m, qh1m = f1m["SKEL_Head"]
            pb, pt = H2P.eval_penis_chain(H2P.v_add(p0m, tuple(off0)), q0m, bend_deg)
            sd = H2P.v_norm(H2P.v_sub(pt, pb))
            mouth = H2P.v_add(H2P.v_add(h1m, tuple(off1)), H2P.q_rot(qh1m, H2P.FR1_MOUTH_IN_HEAD))
            throat = H2P.v_add(H2P.v_add(h1m, tuple(off1)), H2P.q_rot(qh1m, H2P.FR1_THROAT_IN_HEAD))
            od = H2P.v_norm(H2P.v_sub(throat, mouth))
            if H2P.v_dot(sd, od) < 0.85:
                align_oral_head_to_shaft(res_m["actor"], res_f["actor"], gta_mr1, gta_fr1, fc, off0, bend_deg)
                off0, off1, bend_deg, align_summary = H2P.solve_stage_alignment(
                    res_m["actor"], res_f["actor"], gta_mr1, gta_fr1, fc, mode, gmode
                )

        # For wall poses, normalize BOTH actors' shared Y offset so the body part closest to the
        # wall (+Y) sits cleanly at `local_y = +0.08 m` (pressing flush against the wall plane
        # placed at `local_y = +0.22 m` by `furniture.rs` with zero gap and zero brick clipping).
        if anchor_type == "wall":
            wall_bones = ("SKEL_Head", "SKEL_Spine3", "SKEL_Pelvis", "SKEL_L_Hand", "SKEL_R_Hand")
            max_y = -1e9
            for fi in (0, fc // 4, fc // 2, (3 * fc) // 4):
                f0w = H2P.eval_gta6_fk_frame(res_m["actor"], gta_mr1, fi)
                f1w = H2P.eval_gta6_fk_frame(res_f["actor"], gta_fr1, fi)
                for bn in wall_bones:
                    if bn in f0w:
                        max_y = max(max_y, f0w[bn][0][1] + off0[1])
                    if bn in f1w:
                        max_y = max(max_y, f1w[bn][0][1] + off1[1])
            if max_y > -1e8:
                dy_wall = 0.08 - max_y
                off0[1] = round(off0[1] + dy_wall, 4)
                off1[1] = round(off1[1] + dy_wall, 4)

        # Strict car-cabin posture gate: NEVER allow standing animations inside a parked car roof!
        if anchor_type in ("car_front", "car_rear"):
            a0_p_max = a0_h_max = a1_p_max = a1_h_max = -1e9
            floor_min = 1e9
            for fi in (0, fc // 3, (2 * fc) // 3, max(0, fc - 1)):
                f0c = H2P.eval_gta6_fk_frame(res_m["actor"], gta_mr1, fi)
                f1c = H2P.eval_gta6_fk_frame(res_f["actor"], gta_fr1, fi)
                floor_min = min(
                    floor_min,
                    f0c["SKEL_L_Foot"][0][2] + off0[2],
                    f0c["SKEL_R_Foot"][0][2] + off0[2],
                    f1c["SKEL_L_Foot"][0][2] + off1[2],
                    f1c["SKEL_R_Foot"][0][2] + off1[2],
                )
                a0_p_max = max(a0_p_max, f0c["SKEL_Pelvis"][0][2] + off0[2])
                a0_h_max = max(a0_h_max, f0c["SKEL_Head"][0][2] + off0[2])
                a1_p_max = max(a1_p_max, f1c["SKEL_Pelvis"][0][2] + off1[2])
                a1_h_max = max(a1_h_max, f1c["SKEL_Head"][0][2] + off1[2])
            a0_ph, a0_hh = a0_p_max - floor_min, a0_h_max - floor_min
            a1_ph, a1_hh = a1_p_max - floor_min, a1_h_max - floor_min
            if a0_ph > 0.70 or a0_hh > 1.26 or a1_ph > 0.80 or a1_hh > 1.38:
                raise RuntimeError(
                    f"Car cabin posture gate REJECTED '{spec['id']}' ({base}): "
                    f"a0(pelvis={a0_ph:.2f}m, head={a0_hh:.2f}m), a1(pelvis={a1_ph:.2f}m, head={a1_hh:.2f}m) — "
                    f"standing poses are forbidden in '{anchor_type}' packs!"
                )
            # Rigidly lock BOTH actors so actor0's mean SKEL_Pelvis sits at the exact canonical
            # car-seat anchor `(0.00, 0.00, -0.34)` on every stage (0.0 mm change to relative contact,
            # guarantees Jason sits squarely ON TOP of the seat cushion across every stage switch!).
            s_frames = (0, fc // 3, (2 * fc) // 3, max(0, fc - 1))
            px_sum = py_sum = pz_sum = 0.0
            for fi in s_frames:
                p0_fi = H2P.eval_gta6_fk_frame(res_m["actor"], gta_mr1, fi)["SKEL_Pelvis"][0]
                px_sum += p0_fi[0] + off0[0]
                py_sum += p0_fi[1] + off0[1]
                pz_sum += p0_fi[2] + off0[2]
            n_sf = float(len(s_frames))
            dx_seat = 0.0 - (px_sum / n_sf)
            dy_seat = 0.0 - (py_sum / n_sf)
            dz_seat = -0.34 - (pz_sum / n_sf)
            off0 = [round(off0[0] + dx_seat, 4), round(off0[1] + dy_seat, 4), round(off0[2] + dz_seat, 4)]
            off1 = [round(off1[0] + dx_seat, 4), round(off1[1] + dy_seat, 4), round(off1[2] + dz_seat, 4)]

        # Optional per-stage fine yaw/offset override if needed
        if "extra_z" in spec:
            off0[2] = round(off0[2] + spec["extra_z"], 4)
            off1[2] = round(off1[2] + spec["extra_z"], 4)

        fname = f"{spec['id']}.panim"
        out_path = os.path.join(pack_dir, fname)
        write_panim(out_path, fps, fc, True, [res_m["actor"], res_f["actor"]])
        print(
            f"  [OK] {spec['id']:24s} ({fc:3d}f @ {fps:.0f}fps, {len(res_m['actor']['tracks'])}+{len(res_f['actor']['tracks'])}b) "
            f"{align_summary}"
        )
        stages_manifest.append({
            "id": spec["id"],
            "label": spec["label"],
            "file": fname,
            "loop": True,
            "default_speed": spec.get("default_speed", 1.0),
            "strip": spec.get("strip", "full"),
            "actor0_offset": off0,
            "actor1_offset": off1,
            "penis_bend_deg": bend_deg,
        })

    manifest = {
        "id": pack_id,
        "name": pack_name,
        "version": 1,
        "anchor_type": anchor_type,
        "stages": stages_manifest,
    }
    with open(os.path.join(pack_dir, "pack.json"), "w", encoding="utf-8") as f:
        json.dump(manifest, f, indent=2)
    print(f"Wrote pack '{pack_name}' -> {pack_dir} ({len(stages_manifest)} stages)")


def main():
    ap = argparse.ArgumentParser(description="Build Phase 1 VISF crib furniture .panim packs")
    ap.add_argument("--out-dir", default=r"C:\Games\gta 6\wt-visf-furniture\packs")
    ap.add_argument("--only", default="", help="Optional comma-separated pack IDs to rebuild")
    args = ap.parse_args()
    only = {s.strip() for s in args.only.split(",") if s.strip()}

    sky_male = H2P.load_skyrim_skeleton(os.path.join(H2P.RIGS_DIR, "skyrim", "skeleton.hkx"))
    sky_female = H2P.load_skyrim_skeleton(os.path.join(H2P.RIGS_DIR, "skyrim", "skeleton_female.hkx"))
    gta_mr1 = json.load(open(os.path.join(H2P.RIGS_DIR, "gta6_mr1_bind.json"), "r", encoding="utf-8"))
    gta_fr1 = json.load(open(os.path.join(H2P.RIGS_DIR, "gta6_fr1_bind.json"), "r", encoding="utf-8"))

    anub_zip = glob.glob(os.path.join(SKYRIM_PACKS, "Anub*.zip"))[0]
    nck30_zip = glob.glob(os.path.join(SKYRIM_PACKS, "NCK30*.zip"))[0]
    provider = MultiSourceHkxProvider(
        zip_paths=[anub_zip, nck30_zip],
        dir_paths=[
            os.path.join(EXTRACTED_DIR, "billyy_chair"),
            os.path.join(EXTRACTED_DIR, "billyy_table"),
            os.path.join(EXTRACTED_DIR, "billyy_wall"),
            os.path.join(EXTRACTED_DIR, "oare"),
        ],
    )

    try:
        # 1. Crib Couch / Sofa Pack (`anchor_type: "couch"`)
        couch_stages = [
            {"id": "01_sofa_oral",            "label": "Sofa Oral",                 "anim_base": "AnubsASofa_1",        "mode": "oral",    "ground": "actor0", "align_oral_head": True},
            {"id": "02_sofa_cowgirl_slow",    "label": "Sofa Cowgirl (Slow)",       "anim_base": "AnubsASofa_2",        "mode": "vaginal", "ground": "both"},
            {"id": "03_sofa_cowgirl_fast",    "label": "Sofa Cowgirl (Fast)",       "anim_base": "AnubsASofa_4",        "mode": "vaginal", "ground": "both"},
            {"id": "04_sofa_reverse_cg",      "label": "Sofa Reverse Cowgirl",      "anim_base": "AnubsASofa_6",        "mode": "vaginal", "ground": "both"},
            {"id": "05_sofa_leg_up",          "label": "Sofa Leg-Up Ride",          "anim_base": "AnubsASofa_8",        "mode": "vaginal", "ground": "actor0"},
            {"id": "06_couch_behind",         "label": "Couch From Behind",         "anim_base": "AnubsAdultBench_4",   "mode": "vaginal", "ground": "both"},
            {"id": "07_couch_sitting_slow",   "label": "Couch Sitting (Slow)",      "anim_base": "AnubsAdultBench2_2",  "mode": "vaginal", "ground": "both"},
            {"id": "08_couch_sitting_fast",   "label": "Couch Sitting (Fast)",      "anim_base": "AnubsAdultBench2_4",  "mode": "vaginal", "ground": "both"},
            {"id": "09_couch_sideways",       "label": "Couch Sideways",            "anim_base": "AnubsAdultBench2_6",  "mode": "vaginal", "ground": "both"},
            {"id": "10_couch_lap_ride",       "label": "Couch Lap Ride",            "anim_base": "BenchSittingSex_S3",  "mode": "vaginal", "ground": "both"},
        ]
        if not only or "crib_couch" in only:
            build_furniture_pack(
                provider, "crib_couch", "Crib Couch & Sofa Pack (10 Positions)", "couch",
                couch_stages, args.out_dir, sky_male, sky_female, gta_mr1, gta_fr1,
            )

        # 2. Crib Chair Pack (`anchor_type: "chair"`)
        chair_stages = [
            {"id": "01_chair_oral_sit",       "label": "Chair Seated Oral",         "anim_base": "BillyyChair2PBlowjobSitting",         "mode": "oral",    "ground": "both"},
            {"id": "02_chair_deepthroat",     "label": "Chair Deepthroat",          "anim_base": "BillyyChair2PFaceFuck_S2",            "mode": "oral",    "ground": "both"},
            {"id": "03_chair_oare_oral",      "label": "Chair Kneeling Blowjob",    "anim_base": "ChairMaleSittingFellatio_S3",         "mode": "oral",    "ground": "both"},
            {"id": "04_chair_cowgirl",        "label": "Chair Cowgirl",             "anim_base": "BillyyChair2PCowgirl",                "mode": "vaginal", "ground": "actor0"},
            {"id": "05_chair_cg_lean_back",   "label": "Chair Cowgirl Lean Back",   "anim_base": "BillyyChair2PCowgirlLeanBack",        "mode": "vaginal", "ground": "actor0"},
            {"id": "06_chair_squat_ride",     "label": "Chair Squatting Ride",      "anim_base": "BillyyChair2PCowgirlSquatting",       "mode": "vaginal", "ground": "actor0"},
            {"id": "07_chair_reverse_cg",     "label": "Chair Reverse Cowgirl",     "anim_base": "BillyyChair2PReverseCowgirl",         "mode": "vaginal", "ground": "actor0"},
            {"id": "08_chair_bent_over",      "label": "Chair Bent Over",           "anim_base": "BillyyChair2PDoggyService_S3",        "mode": "vaginal", "ground": "both"},
            {"id": "09_chair_missionary",     "label": "Chair Missionary",          "anim_base": "BillyyChair2PMissionary_S2",          "mode": "vaginal", "ground": "both"},
            {"id": "10_chair_anub_cg",        "label": "Chair Lap Cowgirl",         "anim_base": "AnubsAChairCg_4",                     "mode": "vaginal", "ground": "actor0"},
        ]
        if not only or "crib_chair" in only:
            build_furniture_pack(
                provider, "crib_chair", "Crib Chair Pack (10 Positions)", "chair",
                chair_stages, args.out_dir, sky_male, sky_female, gta_mr1, gta_fr1,
            )

        # 3. Crib Table & Kitchen Counter Pack (`anchor_type: "table"`)
        table_stages = [
            {"id": "01_table_oral",           "label": "Table Edge Oral",           "anim_base": "BillyyTable2PBlowjob",                "mode": "oral",    "ground": "actor0"},
            {"id": "02_table_facefuck",       "label": "Table Deepthroat",          "anim_base": "BillyyTable2PFaceFuck",               "mode": "oral",    "ground": "actor0"},
            {"id": "03_table_bent_over",      "label": "Table Bent Over",           "anim_base": "BillyyTable2PBendOver",               "mode": "vaginal", "ground": "both"},
            {"id": "04_table_behind",         "label": "Table From Behind",         "anim_base": "BillyyTable2PBehind",                 "mode": "vaginal", "ground": "both"},
            {"id": "05_table_behind_hips",    "label": "Table From Behind (Fast)",  "anim_base": "BillyyTable2PBehindHoldingHip",       "mode": "vaginal", "ground": "both"},
            {"id": "06_table_missionary",     "label": "Table Missionary",          "anim_base": "BillyyTable2PMissionary",             "mode": "vaginal", "ground": "actor0"},
            {"id": "07_table_leg_up",         "label": "Table Leg Up",              "anim_base": "BillyyTable2PLegUp",                  "mode": "vaginal", "ground": "both"},
            {"id": "08_table_leaning",        "label": "Table Leaning Back",        "anim_base": "BillyyTable2PLeaning",                "mode": "vaginal", "ground": "both"},
            {"id": "09_table_wheelbarrow",    "label": "Table Wheelbarrow",         "anim_base": "BillyyTable2PWheelbarrow",            "mode": "vaginal", "ground": "actor0"},
            {"id": "10_counter_sex_slow",     "label": "Counter Sex (Slow)",        "anim_base": "AnubsAnubCounter_4",                  "mode": "vaginal", "ground": "both"},
            {"id": "11_counter_leg_up",       "label": "Counter Leg Up",            "anim_base": "AnubsAnubCounter_6",                  "mode": "vaginal", "ground": "both"},
            {"id": "12_tabletop_miss",        "label": "Tabletop Missionary",       "anim_base": "AnubsARoundtableMissionary_3",        "mode": "vaginal", "ground": "both"},
        ]
        if not only or "crib_table" in only:
            build_furniture_pack(
                provider, "crib_table", "Crib Table & Counter Pack (12 Positions)", "table",
                table_stages, args.out_dir, sky_male, sky_female, gta_mr1, gta_fr1,
            )

        # 4. Crib Bed Extra Pack (`anchor_type: "bed"`, complements mandy_bedroom_core & billyy_extended)
        bed_extra_stages = [
            {"id": "01_bed_edge_foreplay",    "label": "Bed Edge Foreplay",         "anim_base": "AnubsBedEdge_2",                      "mode": "kiss",        "ground": "both"},
            {"id": "02_bed_edge_oral",        "label": "Bed Edge Oral",             "anim_base": "AnubsBedEdge_3",                      "mode": "oral",        "ground": "both"},
            {"id": "03_bed_edge_sex",         "label": "Bed Edge Penetration",      "anim_base": "AnubsBedEdge_5",                      "mode": "vaginal",     "ground": "both"},
            {"id": "04_bed_cunnilingus",      "label": "Bed Cunnilingus",           "anim_base": "AnubsBed69_3",                        "mode": "cunnilingus", "ground": "both"},
            {"id": "05_bed_69",               "label": "Bed 69",                    "anim_base": "AnubsBed69_5",                        "mode": "oral",        "ground": "both"},
            {"id": "06_bed_boobjob",          "label": "Bed Titjob",                "anim_base": "AnubsABedBoobjob_3",                  "mode": "oral",        "ground": "both"},
            {"id": "07_bed_missionary",       "label": "Bed Missionary",            "anim_base": "AnubsAdultBed_2",                     "mode": "vaginal",     "ground": "both"},
            {"id": "08_bed_deep_miss",        "label": "Bed Deep Missionary",       "anim_base": "AnubsAdultBed_4",                     "mode": "vaginal",     "ground": "both"},
            {"id": "09_bedtime_slow",         "label": "Bedtime Mating (Slow)",     "anim_base": "Nck30Bedtimebreeding_2",              "mode": "vaginal",     "ground": "both"},
            {"id": "10_bedtime_fast",         "label": "Bedtime Mating (Fast)",     "anim_base": "Nck30Bedtimebreeding_4",              "mode": "vaginal",     "ground": "both"},
        ]
        if not only or "crib_bed_extra" in only:
            build_furniture_pack(
                provider, "crib_bed_extra", "Crib Bed Furniture Extras (10 Positions)", "bed",
                bed_extra_stages, args.out_dir, sky_male, sky_female, gta_mr1, gta_fr1,
            )

        # 5. Public & Interior Walls Pack (`anchor_type: "wall"`)
        wall_stages = [
            {"id": "01_wall_oral",            "label": "Wall Kneeling Oral",        "anim_base": "BillyyWall2PBlowjob",            "mode": "oral",    "ground": "auto"},
            {"id": "02_wall_deepthroat",      "label": "Wall Deepthroat",           "anim_base": "BillyyWall2PFaceFuck",           "mode": "oral",    "ground": "auto"},
            {"id": "03_wall_behind",          "label": "Wall From Behind",          "anim_base": "BillyyWall2PBehind",             "mode": "vaginal", "ground": "auto"},
            {"id": "04_wall_bent_over",       "label": "Wall Bent Over",            "anim_base": "BillyyWall2PBehindBendOver",     "mode": "vaginal", "ground": "auto"},
            {"id": "05_wall_pinned",          "label": "Wall Pinned & Lifted",      "anim_base": "BillyyWall2PHoldingPressed",     "mode": "vaginal", "ground": "auto"},
            {"id": "06_wall_carry_leg_up",    "label": "Wall Carrying Leg Up",      "anim_base": "BillyyWall2PHoldingLegUp",       "mode": "vaginal", "ground": "auto"},
            {"id": "07_wall_leg_up",          "label": "Wall Standing Leg Up",      "anim_base": "BillyyWall2PLegUp",              "mode": "vaginal", "ground": "auto"},
            {"id": "08_wall_kneeling",        "label": "Wall Kneeling Behind",      "anim_base": "BillyyWall2PKneeling",           "mode": "vaginal", "ground": "auto"},
            {"id": "09_wall_face_slow",       "label": "Wall Face-to-Face (Slow)",  "anim_base": "AnubsWallfront_3",               "mode": "vaginal", "ground": "auto"},
            {"id": "10_wall_face_fast",       "label": "Wall Face-to-Face (Fast)",  "anim_base": "AnubsWallfront_5",               "mode": "vaginal", "ground": "auto"},
            {"id": "11_wall_pressed_behind",  "label": "Wall Pressed From Behind",  "anim_base": "AnubsWallback_3",                "mode": "vaginal", "ground": "auto"},
            {"id": "12_wall_seduction",       "label": "Wall Seduction",            "anim_base": "Nck30Wallseduction_3",           "mode": "vaginal", "ground": "auto"},
        ]
        if not only or "public_wall" in only:
            build_furniture_pack(
                provider, "public_wall", "Public & Alley Wall Pack (12 Positions)", "wall",
                wall_stages, args.out_dir, sky_male, sky_female, gta_mr1, gta_fr1,
            )

        # 6. Car Front Cabin Pack (`anchor_type: "car_front"` — 100% seated/kneeling, ZERO standing poses)
        car_front_stages = [
            {"id": "01_car_front_kneel_oral", "label": "Front Seat Kneeling Oral",  "anim_base": "BillyyChair2PBlowjobKneeling",   "mode": "oral",    "ground": "actor0"},
            {"id": "02_car_front_lean_oral",  "label": "Front Seat Leaning Oral",   "anim_base": "ChairMaleSittingFellatio_S3",    "mode": "oral",    "ground": "actor0"},
            {"id": "03_car_front_hj_lick",    "label": "Front Seat Handjob & Lick", "anim_base": "BillyyChair2PHandjobLicking",    "mode": "oral",    "ground": "actor0"},
            {"id": "04_car_front_seated_sex", "label": "Front Seat Seated Ride",    "anim_base": "ChairMaleSittingSex_S3",         "mode": "vaginal", "ground": "actor0"},
            {"id": "05_car_front_lap_ride",   "label": "Front Seat Lap Ride",       "anim_base": "ChairMaleSittingSexVariation_S3","mode": "vaginal", "ground": "actor0"},
            {"id": "06_car_front_cowgirl",    "label": "Front Seat Cowgirl",        "anim_base": "BillyyChair2PCowgirl",           "mode": "vaginal", "ground": "actor0"},
            {"id": "07_car_front_lean_back",  "label": "Front Seat Lean Back Ride", "anim_base": "BillyyChair2PCowgirlLeanBack",   "mode": "vaginal", "ground": "actor0"},
            {"id": "08_car_front_reverse_cg", "label": "Front Seat Reverse CG",     "anim_base": "BillyyChair2PReverseCowgirl",    "mode": "vaginal", "ground": "actor0"},
        ]
        if not only or "car_front" in only:
            build_furniture_pack(
                provider, "car_front", "Car Front Seat Pack (8 Seated Positions)", "car_front",
                car_front_stages, args.out_dir, sky_male, sky_female, gta_mr1, gta_fr1,
            )

        # 7. Car Backseat Bench Pack (`anchor_type: "car_rear"` — 100% seated/kneeling, ZERO standing poses)
        car_rear_stages = [
            {"id": "01_car_rear_oral",        "label": "Backseat Oral",             "anim_base": "AnubsASofa_1",                   "mode": "oral",    "ground": "actor0", "align_oral_head": True},
            {"id": "02_car_rear_kneel_oral",  "label": "Backseat Kneeling Oral",    "anim_base": "BillyyChair2PBlowjobKneeling",   "mode": "oral",    "ground": "actor0"},
            {"id": "03_car_rear_cowgirl",     "label": "Backseat Cowgirl",          "anim_base": "AnubsASofa_2",                   "mode": "vaginal", "ground": "auto"},
            {"id": "04_car_rear_low_ride",    "label": "Backseat Low Lap Ride",     "anim_base": "Nck30Chair1_3",                  "mode": "vaginal", "ground": "auto"},
            {"id": "05_car_rear_squat_lean",  "label": "Backseat Lean Back Ride",   "anim_base": "BillyyChair2PCowgirlSquattingLeanBack", "mode": "vaginal", "ground": "actor0"},
            {"id": "06_car_rear_sit_close",   "label": "Backseat Sitting Close",    "anim_base": "AnubsAdultBench2_2",             "mode": "vaginal", "ground": "auto"},
            {"id": "07_car_rear_sideways",    "label": "Backseat Sideways",         "anim_base": "AnubsAdultBench2_6",             "mode": "vaginal", "ground": "auto"},
            {"id": "08_car_rear_lap_ride",    "label": "Backseat Bench Ride",       "anim_base": "BenchSittingSex_S3",             "mode": "vaginal", "ground": "auto"},
        ]
        if not only or "car_rear" in only:
            build_furniture_pack(
                provider, "car_rear", "Car Backseat Pack (8 Seated Positions)", "car_rear",
                car_rear_stages, args.out_dir, sky_male, sky_female, gta_mr1, gta_fr1,
            )
    finally:
        provider.close()


if __name__ == "__main__":
    main()
