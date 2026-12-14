#!/usr/bin/env python3
"""
build_lucia_packs.py — Compile female-oriented VISF `.panim` packs for Lucia from
the local OStim Standalone archive (`C:\Games\gta 6\downloads\skyrim-packs\`):
  - `lucia_pleasure_bed`       (anchor_type="bed",   14 stages: kiss, breast/nipple play, fingering, clit, cunnilingus, facesitting, cowgirl, carry)
  - `lucia_femdom_riding`      (anchor_type="bed",   12 stages: facesitting, mutual 69, femdom cowgirl, Amazon)
  - `lucia_furniture_pleasure` (anchor_type="couch",  8 stages: seated cunnilingus, lap kiss, dominant & romantic couch riding)
  - `lucia_table_pleasure`     (anchor_type="table",  6 stages: counter kiss, fingering, cunnilingus, romantic missionary)
  - `lucia_wall_pleasure`      (anchor_type="wall",   6 stages: wall kiss/breasts, clit, fingering, cunnilingus, romantic carry)

Tags every cunnilingus / facesitting stage with `"oral_role": "male_to_female"` and
`"oral_mouth_open": 1.0`, and mutual 69 with `"oral_role": "mutual_69"`.
"""

import argparse
import glob
import json
import math
import os
import sys
import zipfile

SCRIPT_DIR = os.path.dirname(os.path.abspath(__file__))
INTIMACY_TOOLS = os.path.join(SCRIPT_DIR, "intimacy")
sys.path.insert(0, INTIMACY_TOOLS)

import hkx_to_panim as H2P
from compile_pack import write_panim

SKYRIM_PACKS = r"C:\Games\gta 6\downloads\skyrim-packs"
EXTRACTED_DIR = os.path.join(SKYRIM_PACKS, "_extracted")
SKYRIM_RIGS_DIR = r"C:\Games\gta 6\tools\intimacy\rigs\skyrim"


class MultiSourceHkxProvider:
    """Indexes .hkx files across .zip archives and extracted folders by lowercase basename."""

    def __init__(self, zip_paths, dir_paths):
        self.zips = []
        self.entries = {}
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


def rotate_actor_yaw_z(actor: dict, yaw_deg: float):
    """
    Rigidly rotates an entire retargeted actor clip around the world Z axis by `yaw_deg`
    with 0.0 mm distortion to internal bone chains (operates on `SKEL_ROOT` trans & rot).
    """
    if abs(yaw_deg) < 1e-4:
        return
    qz = H2P.q_axis_angle((0.0, 0.0, 1.0), math.radians(yaw_deg))
    for tr in actor["tracks"]:
        if tr.get("bone_hash") == "SKEL_ROOT":
            if tr.get("rot"):
                tr["rot"] = [H2P.q_norm(H2P.q_mul(qz, q)) for q in tr["rot"]]
            if tr.get("trans"):
                tr["trans"] = [H2P.q_rot(qz, t) for t in tr["trans"]]
            break


def _clamp(v: float, lo: float, hi: float) -> float:
    return max(lo, min(hi, v))


def refine_lucia_alignment(
    actor0: dict,
    actor1: dict,
    gta_mr1: dict,
    gta_fr1: dict,
    fc: int,
    mode: str,
    gmode: str,
    facesit: bool,
):
    """
    Precision contact solver for Lucia packs:
    - Eliminates the +/-14 cm vaginal Z clamp & +/-5 cm cunnilingus clamp residuals that left 4-9 cm gaps.
    - Supports `facesit=True` (keeps male flat on the mattress and moves Lucia onto his mouth).
    - Supports `mode="mutual_69"` (jointly optimizes both male-mouth->vagina AND female-mouth->penis).
    - Always enforces shared floor clearance (never breaks relative contact).
    """
    sframes = sorted(set(int(round(i * (fc - 1) / 11.0)) for i in range(12))) if fc > 1 else [0]
    fk0 = [H2P.eval_gta6_fk_frame(actor0, gta_mr1, fi) for fi in sframes]
    fk1 = [H2P.eval_gta6_fk_frame(actor1, gta_fr1, fi) for fi in sframes]
    sb = ("SKEL_L_Foot", "SKEL_R_Foot", "SKEL_L_Toe0", "SKEL_R_Toe0", "SKEL_L_Calf", "SKEL_R_Calf", "SKEL_Pelvis", "SKEL_Spine2")
    m_min_z = min(f0[b][0][2] for f0 in fk0 for b in sb if b in f0)
    f_min_z = min(f1[b][0][2] for f1 in fk1 for b in sb if b in f1)
    floor_tgt = H2P.GTA6_FLOOR_Z + 0.015

    if mode == "preserve":
        dz = round(floor_tgt - min(m_min_z, f_min_z), 4)
        off0 = [0.0, 0.0, dz]
        off1 = [0.0, 0.0, dz]
        return (
            off0,
            off1,
            0.0,
            f"mode=preserve    bend= +0.0deg minZ=({m_min_z + dz:+.2f},{f_min_z + dz:+.2f}) err=0.0cm",
        )

    if mode == "mutual_69":
        # Ground bottom actor (`gmode`) cleanly first, then pick optimal penis_bend_deg for female oral,
        # and move top actor to minimize the balanced sum of male-mouth->vagina + female-mouth->shaft.
        dz0 = floor_tgt - (f_min_z if gmode == "actor1" else m_min_z)
        off0 = [0.0, 0.0, dz0]
        off1 = [0.0, 0.0, dz0]
        best_bend = 0.0
        best_score = -1e9
        for cand in range(-14, 15, 2):
            sc = 0.0
            for f0, f1 in zip(fk0, fk1):
                p0, q0 = f0["SKEL_Pelvis"]
                h1, qh1 = f1["SKEL_Head"]
                pb, pt = H2P.eval_penis_chain(p0, q0, float(cand))
                sd = H2P.v_norm(H2P.v_sub(pt, pb))
                mp = H2P.v_add(h1, H2P.q_rot(qh1, H2P.FR1_MOUTH_IN_HEAD))
                tp = H2P.v_add(h1, H2P.q_rot(qh1, H2P.FR1_THROAT_IN_HEAD))
                sc += H2P.v_dot(sd, H2P.v_norm(H2P.v_sub(tp, mp)))
            sc -= abs(cand) * 0.012
            if sc > best_score:
                best_score = sc
                best_bend = float(cand)
        # Compute delta for actor0 to reach both contacts (d_cun = vag1 - m0, d_bj = m1 - p50)
        dx = dy = dz = 0.0
        for f0, f1 in zip(fk0, fk1):
            p0, q0 = f0["SKEL_Pelvis"]
            h0, qh0 = f0["SKEL_Head"]
            p1, q1 = f1["SKEL_Pelvis"]
            h1, qh1 = f1["SKEL_Head"]
            m0 = H2P.v_add(H2P.v_add(h0, tuple(off0)), H2P.q_rot(qh0, H2P.MR1_MOUTH_IN_HEAD))
            vag1 = H2P.v_add(H2P.v_add(p1, tuple(off1)), H2P.q_rot(q1, H2P.FR1_VAGINA_IN_PELVIS))
            pb, pt = H2P.eval_penis_chain(H2P.v_add(p0, tuple(off0)), q0, best_bend)
            p50 = H2P.v_add(pb, H2P.v_scale(H2P.v_sub(pt, pb), 0.50))
            m1 = H2P.v_add(H2P.v_add(h1, tuple(off1)), H2P.q_rot(qh1, H2P.FR1_MOUTH_IN_HEAD))
            d_cun = H2P.v_sub(vag1, m0)
            d_bj = H2P.v_sub(m1, p50)
            # Slightly prioritize cunnilingus (60%) since runtime `apply_oral_penis_lock` tracks shaft->mouth
            dx += 0.60 * d_cun[0] + 0.40 * d_bj[0]
            dy += 0.60 * d_cun[1] + 0.40 * d_bj[1]
            dz += 0.60 * d_cun[2] + 0.40 * d_bj[2]
        n = float(len(sframes))
        dx /= n; dy /= n; dz /= n
        if gmode == "actor1":
            off0[0] += _clamp(dx, -0.20, 0.20)
            off0[1] += _clamp(dy, -0.20, 0.20)
            off0[2] += _clamp(dz, -0.16, 0.16)
        else:
            off1[0] -= _clamp(dx, -0.20, 0.20)
            off1[1] -= _clamp(dy, -0.20, 0.20)
            off1[2] -= _clamp(dz, -0.16, 0.16)
        lowest = min(m_min_z + off0[2], f_min_z + off1[2])
        if lowest < H2P.GTA6_FLOOR_Z - 0.02:
            lift = (H2P.GTA6_FLOOR_Z + 0.01) - lowest
            off0[2] += lift
            off1[2] += lift
        # Compute mean residual errors
        ec = eb = 0.0
        for f0, f1 in zip(fk0, fk1):
            p0, q0 = f0["SKEL_Pelvis"]; h0, qh0 = f0["SKEL_Head"]
            p1, q1 = f1["SKEL_Pelvis"]; h1, qh1 = f1["SKEL_Head"]
            m0 = H2P.v_add(H2P.v_add(h0, tuple(off0)), H2P.q_rot(qh0, H2P.MR1_MOUTH_IN_HEAD))
            vag1 = H2P.v_add(H2P.v_add(p1, tuple(off1)), H2P.q_rot(q1, H2P.FR1_VAGINA_IN_PELVIS))
            pb, pt = H2P.eval_penis_chain(H2P.v_add(p0, tuple(off0)), q0, best_bend)
            p50 = H2P.v_add(pb, H2P.v_scale(H2P.v_sub(pt, pb), 0.50))
            m1 = H2P.v_add(H2P.v_add(h1, tuple(off1)), H2P.q_rot(qh1, H2P.FR1_MOUTH_IN_HEAD))
            dc = H2P.v_sub(vag1, m0); db = H2P.v_sub(m1, p50)
            ec += math.sqrt(H2P.v_dot(dc, dc))
            eb += math.sqrt(H2P.v_dot(db, db))
        ec /= n; eb /= n
        return (
            [round(v, 4) for v in off0],
            [round(v, 4) for v in off1],
            round(best_bend, 1),
            f"mode=mutual_69   bend={best_bend:+5.1f}deg minZ=({m_min_z+off0[2]:+.2f},{f_min_z+off1[2]:+.2f}) m0v1={ec*100:.1f}cm m1p0={eb*100:.1f}cm",
        )

    # Standard solve first (gets exact bend_deg & grounding)
    off0, off1, bend_deg, align_summary = H2P.solve_stage_alignment(
        actor0, actor1, gta_mr1, gta_fr1, fc, mode, gmode
    )

    if mode == "vaginal":
        # Refine residual vaginal contact delta cleanly up to +/-0.24m so Z/XY clamps never leave 4-8 cm gaps!
        dx = dy = dz = 0.0
        for f0, f1 in zip(fk0, fk1):
            p0, q0 = f0["SKEL_Pelvis"]
            p1, q1 = f1["SKEL_Pelvis"]
            pb, pt = H2P.eval_penis_chain(H2P.v_add(p0, tuple(off0)), q0, bend_deg)
            p35 = H2P.v_add(pb, H2P.v_scale(H2P.v_sub(pt, pb), 0.35))
            vag = H2P.v_add(H2P.v_add(p1, tuple(off1)), H2P.q_rot(q1, H2P.FR1_VAGINA_IN_PELVIS))
            d = H2P.v_sub(p35, vag)
            dx += d[0]; dy += d[1]; dz += d[2]
        n = float(len(sframes))
        dx /= n; dy /= n; dz /= n
        if gmode == "actor1":
            off0[0] -= _clamp(dx, -0.10, 0.10)
            off0[1] -= _clamp(dy, -0.10, 0.10)
            off0[2] -= _clamp(dz, -0.12, 0.12)
        else:
            off1[0] += _clamp(dx, -0.10, 0.10)
            off1[1] += _clamp(dy, -0.10, 0.10)
            off1[2] += _clamp(dz, -0.12, 0.12)

    elif mode == "cunnilingus":
        # Re-solve cleanly without the old +/-5 cm clamp; for facesitting move actor1 onto grounded actor0's mouth!
        dz_base = floor_tgt - (m_min_z if gmode == "actor0" else f_min_z)
        off0 = [0.0, 0.0, dz_base]
        off1 = [0.0, 0.0, dz_base]
        dx = dy = dz = 0.0
        for f0, f1 in zip(fk0, fk1):
            h0, qh0 = f0["SKEL_Head"]
            p1, q1 = f1["SKEL_Pelvis"]
            m0 = H2P.v_add(H2P.v_add(h0, tuple(off0)), H2P.q_rot(qh0, H2P.MR1_MOUTH_IN_HEAD))
            vag = H2P.v_add(H2P.v_add(p1, tuple(off1)), H2P.q_rot(q1, H2P.FR1_VAGINA_IN_PELVIS))
            d = H2P.v_sub(vag, m0)
            dx += d[0]; dy += d[1]; dz += d[2]
        n = float(len(sframes))
        dx /= n; dy /= n; dz /= n
        if facesit:
            # Male lies flat on mattress -> move Lucia smoothly onto his mouth!
            off1[0] -= _clamp(dx, -0.22, 0.22)
            off1[1] -= _clamp(dy, -0.22, 0.22)
            off1[2] -= _clamp(dz, -0.18, 0.18)
        else:
            # Female sits/lies/stands -> move Male smoothly onto her vagina!
            off0[0] += _clamp(dx, -0.22, 0.22)
            off0[1] += _clamp(dy, -0.22, 0.22)
            off0[2] += _clamp(dz, -0.18, 0.18)

    # Shared floor safety pass (lifts both actors equally so relative contact changes by 0.0 mm)
    lowest = min(m_min_z + off0[2], f_min_z + off1[2])
    if lowest < H2P.GTA6_FLOOR_Z - 0.02:
        lift = (H2P.GTA6_FLOOR_Z + 0.01) - lowest
        off0[2] += lift
        off1[2] += lift

    # Recompute exact residual error for build log
    errs = []
    for f0, f1 in zip(fk0, fk1):
        p0, q0 = f0["SKEL_Pelvis"]; p1, q1 = f1["SKEL_Pelvis"]
        if mode == "vaginal":
            pb, pt = H2P.eval_penis_chain(H2P.v_add(p0, tuple(off0)), q0, bend_deg)
            src = H2P.v_add(pb, H2P.v_scale(H2P.v_sub(pt, pb), 0.35))
            tgt = H2P.v_add(H2P.v_add(p1, tuple(off1)), H2P.q_rot(q1, H2P.FR1_VAGINA_IN_PELVIS))
        elif mode == "cunnilingus":
            h0, qh0 = f0["SKEL_Head"]
            src = H2P.v_add(H2P.v_add(h0, tuple(off0)), H2P.q_rot(qh0, H2P.MR1_MOUTH_IN_HEAD))
            tgt = H2P.v_add(H2P.v_add(p1, tuple(off1)), H2P.q_rot(q1, H2P.FR1_VAGINA_IN_PELVIS))
        else:
            h0, qh0 = f0["SKEL_Head"]; h1, qh1 = f1["SKEL_Head"]
            src = H2P.v_add(H2P.v_add(h0, tuple(off0)), H2P.q_rot(qh0, H2P.MR1_MOUTH_IN_HEAD))
            tgt = H2P.v_add(H2P.v_add(h1, tuple(off1)), H2P.q_rot(qh1, H2P.FR1_MOUTH_IN_HEAD))
        d = H2P.v_sub(src, tgt)
        errs.append(math.sqrt(H2P.v_dot(d, d)))
    mean_err = sum(errs) / len(errs)
    return (
        [round(v, 4) for v in off0],
        [round(v, 4) for v in off1],
        round(bend_deg, 1),
        f"mode={mode:11s} bend={bend_deg:+5.1f}deg minZ=({m_min_z+off0[2]:+.2f},{f_min_z+off1[2]:+.2f}) err={mean_err*100:.1f}cm",
    )


def build_pack(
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

        # Optional rigid scene yaw rotation so furniture poses face the exact right room/wall direction
        yaw_deg = float(spec.get("yaw_deg", 0.0))
        if abs(yaw_deg) > 1e-4:
            rotate_actor_yaw_z(res_m["actor"], yaw_deg)
            rotate_actor_yaw_z(res_f["actor"], yaw_deg)

        mode = spec.get("mode", "vaginal")
        gmode = spec.get("ground", "auto")
        if gmode in ("auto", "both"):
            sf = [0, fc // 2, max(0, fc - 1)]
            sb = ("SKEL_L_Foot", "SKEL_R_Foot", "SKEL_L_Toe0", "SKEL_R_Toe0", "SKEL_L_Calf", "SKEL_R_Calf", "SKEL_Pelvis")
            mz = min(
                H2P.eval_gta6_fk_frame(res_m["actor"], gta_mr1, fi)[b][0][2]
                for fi in sf for b in sb if b in H2P.eval_gta6_fk_frame(res_m["actor"], gta_mr1, fi)
            )
            fz = min(
                H2P.eval_gta6_fk_frame(res_f["actor"], gta_fr1, fi)[b][0][2]
                for fi in sf for b in sb if b in H2P.eval_gta6_fk_frame(res_f["actor"], gta_fr1, fi)
            )
            gmode = "actor0" if mz <= fz else "actor1"

        off0, off1, bend_deg, align_summary = refine_lucia_alignment(
            res_m["actor"],
            res_f["actor"],
            gta_mr1,
            gta_fr1,
            fc,
            mode,
            gmode,
            facesit=bool(spec.get("facesit", False)),
        )

        # Shared rigid anchor-space placement (0.0 mm change to actor-to-actor contact!)
        sframes = (0, fc // 4, fc // 2, (3 * fc) // 4, max(0, fc - 1))
        if anchor_type == "bed":
            # Center midpoint of both actors' pelvises onto `(0.0, 0.0)` so nobody drifts off the mattress edge
            cx = cy = 0.0
            for fi in sframes:
                f0b = H2P.eval_gta6_fk_frame(res_m["actor"], gta_mr1, fi)
                f1b = H2P.eval_gta6_fk_frame(res_f["actor"], gta_fr1, fi)
                cx += 0.5 * ((f0b["SKEL_Pelvis"][0][0] + off0[0]) + (f1b["SKEL_Pelvis"][0][0] + off1[0]))
                cy += 0.5 * ((f0b["SKEL_Pelvis"][0][1] + off0[1]) + (f1b["SKEL_Pelvis"][0][1] + off1[1]))
            cx /= len(sframes)
            cy /= len(sframes)
            off0[0] = round(off0[0] - cx, 4)
            off1[0] = round(off1[0] - cx, 4)
            off0[1] = round(off0[1] - cy, 4)
            off1[1] = round(off1[1] - cy, 4)

        elif anchor_type == "couch":
            # Lock the seated actor's mean pelvis squarely onto the canonical couch cushion `(0.00, +0.02, -0.26)`
            # matching `crib_couch`'s proven `AnubsASofa_2` at `(0.00, +0.06, -0.26)` (backrest at +Y, outward -Y).
            seat_actor = int(spec.get("seat_actor", 0))
            sx = sy = sz = 0.0
            for fi in sframes:
                if seat_actor == 1:
                    p = H2P.eval_gta6_fk_frame(res_f["actor"], gta_fr1, fi)["SKEL_Pelvis"][0]
                    sx += p[0] + off1[0]; sy += p[1] + off1[1]; sz += p[2] + off1[2]
                else:
                    p = H2P.eval_gta6_fk_frame(res_m["actor"], gta_mr1, fi)["SKEL_Pelvis"][0]
                    sx += p[0] + off0[0]; sy += p[1] + off0[1]; sz += p[2] + off0[2]
            n = float(len(sframes))
            dx_c = 0.0 - (sx / n)
            dy_c = 0.02 - (sy / n)
            # Gentle shared Z seat snap (never push feet deeper than -0.97m)
            dz_want = -0.26 - (sz / n)
            sb_c = ("SKEL_L_Foot", "SKEL_R_Foot", "SKEL_L_Toe0", "SKEL_R_Toe0", "SKEL_L_Calf", "SKEL_R_Calf", "SKEL_Pelvis")
            cur_min_z = min(
                min(H2P.eval_gta6_fk_frame(res_m["actor"], gta_mr1, fi)[b][0][2] + off0[2] for b in sb_c)
                for fi in sframes
            )
            cur_min_z = min(
                cur_min_z,
                min(
                    min(H2P.eval_gta6_fk_frame(res_f["actor"], gta_fr1, fi)[b][0][2] + off1[2] for b in sb_c)
                    for fi in sframes
                ),
            )
            dz_c = max(dz_want, -0.95 - cur_min_z)
            dz_c = _clamp(dz_c, -0.10, 0.12)
            off0 = [round(off0[0] + dx_c, 4), round(off0[1] + dy_c, 4), round(off0[2] + dz_c, 4)]
            off1 = [round(off1[0] + dx_c, 4), round(off1[1] + dy_c, 4), round(off1[2] + dz_c, 4)]

        elif anchor_type == "table":
            # Center Lucia's mean pelvis X to `0.0` so she sits/leans squarely centered on the table/counter
            fx_sum = 0.0
            for fi in sframes:
                fx_sum += H2P.eval_gta6_fk_frame(res_f["actor"], gta_fr1, fi)["SKEL_Pelvis"][0][0] + off1[0]
            dx_t = -(fx_sum / len(sframes))
            off0[0] = round(off0[0] + dx_t, 4)
            off1[0] = round(off1[0] + dx_t, 4)

        elif anchor_type == "wall":
            # Center Lucia's mean pelvis X to `0.0` and press closest body part flush to wall plane `maxY = +0.08 m`
            fx_sum = 0.0
            for fi in sframes:
                fx_sum += H2P.eval_gta6_fk_frame(res_f["actor"], gta_fr1, fi)["SKEL_Pelvis"][0][0] + off1[0]
            dx_w = -(fx_sum / len(sframes))
            off0[0] = round(off0[0] + dx_w, 4)
            off1[0] = round(off1[0] + dx_w, 4)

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

        fname = f"{spec['id']}.panim"
        out_path = os.path.join(pack_dir, fname)
        write_panim(out_path, fps, fc, True, [res_m["actor"], res_f["actor"]])
        print(
            f"  [OK] {spec['id']:28s} ({fc:3d}f @ {fps:.0f}fps, {len(res_m['actor']['tracks'])}+{len(res_f['actor']['tracks'])}b) "
            f"{align_summary} off0=({off0[0]:+.2f},{off0[1]:+.2f},{off0[2]:+.2f}) off1=({off1[0]:+.2f},{off1[1]:+.2f},{off1[2]:+.2f})"
        )

        entry = {
            "id": spec["id"],
            "label": spec["label"],
            "file": fname,
            "loop": True,
            "default_speed": spec.get("default_speed", 1.0),
            "strip": spec.get("strip", "full"),
            "actor0_offset": off0,
            "actor1_offset": off1,
            "penis_bend_deg": bend_deg,
        }
        if "oral_role" in spec:
            entry["oral_role"] = spec["oral_role"]
        if "oral_mouth_open" in spec:
            entry["oral_mouth_open"] = spec["oral_mouth_open"]
        stages_manifest.append(entry)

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
    ap = argparse.ArgumentParser(description="Build Lucia female-oriented VISF .panim packs")
    ap.add_argument("--out-dir", default=os.path.join(os.path.dirname(SCRIPT_DIR), "packs"))
    ap.add_argument("--only", default="", help="Optional comma-separated pack IDs to rebuild")
    args = ap.parse_args()
    only = {s.strip() for s in args.only.split(",") if s.strip()}

    sky_male = H2P.load_skyrim_skeleton(os.path.join(SKYRIM_RIGS_DIR, "skeleton.hkx"))
    sky_female = H2P.load_skyrim_skeleton(os.path.join(SKYRIM_RIGS_DIR, "skeleton_female.hkx"))
    gta_mr1 = json.load(open(os.path.join(H2P.RIGS_DIR, "gta6_mr1_bind.json"), "r", encoding="utf-8"))
    gta_fr1 = json.load(open(os.path.join(H2P.RIGS_DIR, "gta6_fr1_bind.json"), "r", encoding="utf-8"))

    anub_zip = glob.glob(os.path.join(SKYRIM_PACKS, "Anub*.zip"))[0]
    nck30_zip = glob.glob(os.path.join(SKYRIM_PACKS, "NCK30*.zip"))[0]
    nibbles_zip = glob.glob(os.path.join(SKYRIM_PACKS, "Nibbles*.zip"))[0]
    provider = MultiSourceHkxProvider(
        zip_paths=[anub_zip, nck30_zip, nibbles_zip],
        dir_paths=[
            os.path.join(EXTRACTED_DIR, "billyy_chair"),
            os.path.join(EXTRACTED_DIR, "billyy_table"),
            os.path.join(EXTRACTED_DIR, "billyy_wall"),
            os.path.join(EXTRACTED_DIR, "oare"),
        ],
    )

    try:
        # 1. Lucia Pleasure & Foreplay Pack (`anchor_type: "bed"`, 14 stages)
        pleasure_bed_stages = [
            {"id": "01_standing_kiss_breasts",   "label": "Romantic Kiss & Breast Caress", "anim_base": "AnubsSinner_1",           "mode": "kiss",        "ground": "actor0", "strip": "top",  "oral_role": "none"},
            {"id": "02_foreplay_clit_caress",    "label": "Clit & Breast Foreplay",        "anim_base": "AnubsForeplay_1",         "mode": "preserve",    "strip": "full", "oral_role": "none"},
            {"id": "03_nipple_licking",          "label": "Nipple Licking & Breast Play",  "anim_base": "Nck30Carnalcuisine_3",    "mode": "preserve",    "strip": "full", "oral_role": "none"},
            {"id": "04_romantic_fingering",      "label": "Romantic Kiss & Fingering",     "anim_base": "AnubsABed2_1",            "mode": "preserve",    "strip": "full", "oral_role": "none"},
            {"id": "05_deep_fingering",          "label": "Deep Vaginal Fingering",        "anim_base": "AnubsForeplay_4",         "mode": "preserve",    "strip": "full", "oral_role": "none"},
            {"id": "06_cunnilingus_foreplay",    "label": "Cunnilingus & Fingering",       "anim_base": "AnubsForeplay_3",         "mode": "cunnilingus", "ground": "actor1", "strip": "full", "oral_role": "male_to_female", "oral_mouth_open": 1.0},
            {"id": "07_cunnilingus_clit",        "label": "Cunnilingus & Clit Tease",      "anim_base": "AnubsForeplay_6",         "mode": "cunnilingus", "ground": "actor0", "facesit": True, "strip": "full", "oral_role": "male_to_female", "oral_mouth_open": 1.0},
            {"id": "08_kneel_cunnilingus_slow",  "label": "Kneeling Cunnilingus (Slow)",   "anim_base": "NibblesCunnilingus_1",    "mode": "cunnilingus", "ground": "actor1", "strip": "full", "oral_role": "male_to_female", "oral_mouth_open": 1.0},
            {"id": "09_kneel_cunnilingus_deep",  "label": "Kneeling Cunnilingus (Deep)",   "anim_base": "NibblesCunnilingus_3",    "mode": "cunnilingus", "ground": "actor1", "strip": "full", "oral_role": "male_to_female", "oral_mouth_open": 1.0},
            {"id": "10_facesitting_pleasure",    "label": "Facesitting Pleasure",          "anim_base": "NibblesFacesitting_3",    "mode": "cunnilingus", "ground": "actor0", "facesit": True, "strip": "full", "oral_role": "male_to_female", "oral_mouth_open": 1.0},
            {"id": "11_romantic_cowgirl",        "label": "Romantic Cowgirl",              "anim_base": "NibblesCowgirl5_5",       "mode": "vaginal",     "ground": "actor0", "strip": "full", "oral_role": "none"},
            {"id": "12_passionate_missionary",   "label": "Passionate Missionary",         "anim_base": "AnubsAdultmissionary_6",  "mode": "vaginal",     "ground": "actor1", "strip": "full", "oral_role": "none"},
            {"id": "13_spooning_clit_rub",       "label": "Spooning & Clit Rub",           "anim_base": "AnubsBlankonSpooning_5",  "mode": "vaginal",     "ground": "actor1", "strip": "full", "oral_role": "none"},
            {"id": "14_romantic_carry",          "label": "Romantic Carry Embrace",        "anim_base": "AnubsHold_5",             "mode": "vaginal",     "ground": "actor0", "strip": "full", "oral_role": "none"},
        ]
        if not only or "lucia_pleasure_bed" in only:
            build_pack(
                provider, "lucia_pleasure_bed", "Lucia Pleasure & Foreplay (14 Positions)", "bed",
                pleasure_bed_stages, args.out_dir, sky_male, sky_female, gta_mr1, gta_fr1,
            )

        # 2. Lucia Femdom & Dominant Riding Pack (`anchor_type: "bed"`, 12 stages)
        femdom_riding_stages = [
            {"id": "01_femdom_facesit_control",  "label": "Facesitting Head Control",      "anim_base": "AnubsFacesit_2",          "mode": "cunnilingus", "ground": "actor1", "strip": "full", "oral_role": "male_to_female", "oral_mouth_open": 1.0},
            {"id": "02_femdom_facesit_ride",     "label": "Dominant Facesitting",          "anim_base": "AnubsFacesit_4",          "mode": "cunnilingus", "ground": "actor0", "facesit": True, "strip": "full", "oral_role": "male_to_female", "oral_mouth_open": 1.0},
            {"id": "03_femdom_facesit_hair",     "label": "Facesitting Hair Pull",         "anim_base": "AnubsFacesit_5",          "mode": "cunnilingus", "ground": "actor0", "facesit": True, "strip": "full", "oral_role": "male_to_female", "oral_mouth_open": 1.0},
            {"id": "04_femdom_facesit_worship",  "label": "Facesitting Worship",           "anim_base": "NibblesFacesitting_4",    "mode": "cunnilingus", "ground": "actor0", "facesit": True, "strip": "full", "oral_role": "male_to_female", "oral_mouth_open": 1.0},
            {"id": "05_femdom_69",               "label": "Dominant 69",                   "anim_base": "AnubsAnubfemdom_2",       "mode": "mutual_69",   "ground": "actor1", "strip": "full", "oral_role": "mutual_69",      "oral_mouth_open": 1.0},
            {"id": "06_femdom_cowgirl_slow",     "label": "Femdom Cowgirl (Slow)",         "anim_base": "AnubsAfc2_2",             "mode": "vaginal",     "ground": "actor0", "strip": "full", "oral_role": "none"},
            {"id": "07_femdom_cowgirl_fast",     "label": "Femdom Cowgirl (Fast)",         "anim_base": "AnubsAfc2_4",             "mode": "vaginal",     "ground": "actor0", "strip": "full", "oral_role": "none"},
            {"id": "08_femdom_cowgirl_kiss",     "label": "Femdom Cowgirl Kiss",           "anim_base": "AnubsAfc2_6",             "mode": "vaginal",     "ground": "actor0", "strip": "full", "oral_role": "none"},
            {"id": "09_femdom_dom_riding",       "label": "Dominant Riding",               "anim_base": "AnubsAnubdomcow_4",       "mode": "vaginal",     "ground": "actor0", "strip": "full", "oral_role": "none"},
            {"id": "10_amazon_press_slow",       "label": "Amazon Position (Slow)",        "anim_base": "AnubsAmazon_3",           "mode": "vaginal",     "ground": "actor1", "strip": "full", "oral_role": "none"},
            {"id": "11_amazon_press_fast",       "label": "Amazon Position (Fast)",        "anim_base": "AnubsAAmazon_4",          "mode": "vaginal",     "ground": "actor1", "strip": "full", "oral_role": "none"},
            {"id": "12_femdom_amazon_deep",      "label": "Femdom Amazon Deep",            "anim_base": "AnubsAnubfemdom_4",       "mode": "vaginal",     "ground": "actor1", "strip": "full", "oral_role": "none"},
        ]
        if not only or "lucia_femdom_riding" in only:
            build_pack(
                provider, "lucia_femdom_riding", "Lucia Femdom & Riding (12 Positions)", "bed",
                femdom_riding_stages, args.out_dir, sky_male, sky_female, gta_mr1, gta_fr1,
            )

        # 3. Lucia Furniture Pleasure — Couch/Sofa (`anchor_type: "couch"`, 8 stages)
        # Note: `furniture.rs` puts couch backrest at +Y and room outward at -Y (seated actor faces -90 deg).
        couch_pleasure_stages = [
            {"id": "01_couch_cunnilingus",       "label": "Couch Seated Cunnilingus",      "anim_base": "AnubsAfThroneFemdom_1",   "mode": "cunnilingus", "ground": "actor1", "seat_actor": 1, "strip": "full", "oral_role": "male_to_female", "oral_mouth_open": 1.0},
            {"id": "02_couch_romantic_kiss",     "label": "Couch Lap Kiss & Embrace",      "anim_base": "AnubsAfAChairCg_2",       "mode": "kiss",        "ground": "actor0", "seat_actor": 0, "strip": "top",  "oral_role": "none"},
            {"id": "03_couch_femdom_ride_slow",  "label": "Couch Dominant Ride (Slow)",    "anim_base": "AnubsAfThroneFemdom_3",   "mode": "vaginal",     "ground": "actor0", "seat_actor": 0, "yaw_deg": 180.0, "strip": "full", "oral_role": "none"},
            {"id": "04_couch_femdom_ride_fast",  "label": "Couch Dominant Ride (Fast)",    "anim_base": "AnubsAfThroneFemdom_4",   "mode": "vaginal",     "ground": "actor0", "seat_actor": 0, "yaw_deg": 180.0, "strip": "full", "oral_role": "none"},
            {"id": "05_couch_romantic_cg",       "label": "Couch Romantic Cowgirl",        "anim_base": "AnubsAfAChairCg_4",       "mode": "vaginal",     "ground": "actor0", "seat_actor": 0, "strip": "full", "oral_role": "none"},
            {"id": "06_couch_reverse_cg",        "label": "Couch Reverse Cowgirl",         "anim_base": "AnubsAfASofa_7",          "mode": "vaginal",     "ground": "actor0", "seat_actor": 0, "yaw_deg": 180.0, "strip": "full", "oral_role": "none"},
            {"id": "07_couch_clit_reverse_cg",   "label": "Couch Reverse CG & Clit",       "anim_base": "AnubsAfAChairCg_6",       "mode": "vaginal",     "ground": "actor0", "seat_actor": 0, "strip": "full", "oral_role": "none"},
            {"id": "08_couch_sofa_romantic",     "label": "Sofa Romantic Ride",            "anim_base": "AnubsAfASofa_5",          "mode": "vaginal",     "ground": "actor0", "seat_actor": 0, "strip": "full", "oral_role": "none"},
        ]
        if not only or "lucia_furniture_pleasure" in only:
            build_pack(
                provider, "lucia_furniture_pleasure", "Lucia Couch Pleasure (8 Positions)", "couch",
                couch_pleasure_stages, args.out_dir, sky_male, sky_female, gta_mr1, gta_fr1,
            )

        # 4. Lucia Table & Counter Pleasure (`anchor_type: "table"`, 6 stages)
        table_pleasure_stages = [
            {"id": "01_table_romantic_kiss",     "label": "Counter Romantic Kiss",         "anim_base": "AnubsAfAdultBarTable_1",         "mode": "kiss",        "ground": "actor0", "strip": "top",  "oral_role": "none"},
            {"id": "02_table_fingering",         "label": "Counter Fingering",             "anim_base": "AnubsAnubCounter_2",             "mode": "preserve",    "strip": "full", "oral_role": "none"},
            {"id": "03_table_cunnilingus",       "label": "Counter Cunnilingus",           "anim_base": "AnubsAnubCounter_3",             "mode": "cunnilingus", "ground": "actor0", "strip": "full", "oral_role": "male_to_female", "oral_mouth_open": 1.0},
            {"id": "04_table_cunnilingus_fng",   "label": "Table Cunnilingus & Fingering", "anim_base": "AnubsAInvTable_2",               "mode": "cunnilingus", "ground": "actor0", "strip": "full", "oral_role": "male_to_female", "oral_mouth_open": 1.0},
            {"id": "05_table_edge_cunnilingus",  "label": "Table Edge Cunnilingus",        "anim_base": "AnubsAfARoundtableMissionary_1", "mode": "cunnilingus", "ground": "actor0", "strip": "full", "oral_role": "male_to_female", "oral_mouth_open": 1.0},
            {"id": "06_table_romantic_miss",     "label": "Table Romantic Missionary",     "anim_base": "AnubsAInvTable_7",               "mode": "vaginal",     "ground": "actor0", "strip": "full", "oral_role": "none"},
        ]
        if not only or "lucia_table_pleasure" in only:
            build_pack(
                provider, "lucia_table_pleasure", "Lucia Table & Counter Pleasure (6 Positions)", "table",
                table_pleasure_stages, args.out_dir, sky_male, sky_female, gta_mr1, gta_fr1,
            )

        # 5. Lucia Wall Pleasure (`anchor_type: "wall"`, 6 stages)
        # Note: `furniture.rs` places the wall plane at +Y = +0.22m (outward -Y = -90 deg).
        wall_pleasure_stages = [
            {"id": "01_wall_kiss_breasts",       "label": "Wall Kiss & Breast Play",       "anim_base": "AnubsWallside_1",                "mode": "kiss",        "ground": "actor0", "strip": "top",  "oral_role": "none"},
            {"id": "02_wall_clit_tease",         "label": "Wall Clit Stimulation",         "anim_base": "AnubsAWallc_1",                  "mode": "preserve",    "strip": "full", "oral_role": "none"},
            {"id": "03_wall_fingering",          "label": "Wall Standing Fingering",       "anim_base": "BillyyWall2PFingering",          "mode": "preserve",    "strip": "full", "oral_role": "none"},
            {"id": "04_wall_cunnilingus",        "label": "Wall Standing Cunnilingus",     "anim_base": "AnubsAWallc_3",                  "mode": "cunnilingus", "ground": "actor0", "yaw_deg": -39.0, "strip": "full", "oral_role": "male_to_female", "oral_mouth_open": 1.0},
            {"id": "05_wall_carry_romantic",     "label": "Wall Romantic Carry",           "anim_base": "AnubsWallfront_1",               "mode": "vaginal",     "ground": "actor0", "strip": "full", "oral_role": "none"},
            {"id": "06_wall_seduction_kiss",     "label": "Wall Passionate Kiss & Ride",   "anim_base": "Nck30Wallseduction_5",           "mode": "vaginal",     "ground": "actor0", "strip": "full", "oral_role": "none"},
        ]
        if not only or "lucia_wall_pleasure" in only:
            build_pack(
                provider, "lucia_wall_pleasure", "Lucia Wall Pleasure (6 Positions)", "wall",
                wall_pleasure_stages, args.out_dir, sky_male, sky_female, gta_mr1, gta_fr1,
            )
    finally:
        provider.close()


if __name__ == "__main__":
    main()
