#!/usr/bin/env python3
"""
hkx_to_panim.py — Direct Skyrim SE (Havok hk_2010.2.0-r1) + OStim Standalone -> GTA 6 .panim converter.

Decodes Havok `hkaSkeleton` (XPMSSE `skeleton.hkx` / `skeleton_female.hkx`) and
`hkaSplineCompressedAnimation` (B-spline 8/16-bit scalars + THREECOMP40/48/POLAR32/UNCOMPRESSED
quaternions) directly in pure Python, retargets world-space bind-pose deltas onto GTA 6's exact
`mr1` (male/Jason) and `fr1` (female/Mandy) `crSkeletonData` bind poses extracted from `packs.rpf`,
and writes drop-in `.panim` v1 packs + `pack.json` manifests for `bbc-mods/mods/intimacy`.
"""

import argparse
import json
import math
import os
import struct
import sys
import zipfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from compile_pack import joaat32, write_panim

SCRIPT_DIR = os.path.dirname(os.path.abspath(__file__))
RIGS_DIR = os.path.join(SCRIPT_DIR, "rigs")
# Proportional scale matching GTA 6 mr1/fr1 body heights (1.61m / 1.52m) vs Skyrim skeleton (120.3 u)
SKYRIM_SCALE = 0.0131
GTA6_FLOOR_Z = -0.965          # Floor Z in GTA 6 CPed skeleton local space (SKEL_L_Toe0 ~ -0.966 m)

# Exact 180-degree rotation around Z: maps Skyrim (-X=Left, +Y=Front, +Z=Up) -> GTA 6 (+X=Left, -Y=Front, +Z=Up)
Q_SKYRIM_TO_GTA6 = (0.0, 0.0, 1.0, 0.0)

# Exact MH_C_PenisBase..Tip bind transforms extracted from core_restofworld.rpf @ 0xb23010
PENIS_BIND = [
    ("MH_C_PenisBase", (0.1440, 0.1108, 0.0000), (0.0, 0.0, 0.4232, 0.9060), 52.0, (1.45, 1.15, 1.15), True),
    ("MH_C_Penis01",   (0.0020, 0.0109, 0.0000), (0.0, 0.0, -0.1507, 0.9886), 20.0, (1.00, 1.00, 1.00), False),
    ("MH_C_Penis02",   (0.0402, -0.0048, 0.0000), (0.0, 0.0, -0.1111, 0.9938), 14.0, (1.00, 1.00, 1.00), False),
    ("MH_C_Penis03",   (0.0413, -0.0069, 0.0000), (0.0, 0.0, -0.1662, 0.9861), 14.0, (1.00, 1.00, 1.00), False),
    ("MH_C_PenisHead", (0.0055, -0.0100, 0.0000), (0.0, 0.0, 0.0, 1.0),         4.0, (1.00, 1.00, 1.00), False),
    ("MH_C_PenisTip",  (0.0191, 0.0000, 0.0000), (0.0, 0.0, 0.0, 1.0),         0.0, (1.00, 1.00, 1.00), False),
]
# Exact bodygenitalsgen_fr1_008 vaginal entrance in SKEL_Pelvis local space (core_restofworld.rpf @ 0xb01010)
FR1_VAGINA_IN_PELVIS = (0.1333, 0.0150, 0.0000)
# Inner pelvic target (vaginal canal axis points from FR1_VAGINA_IN_PELVIS toward FR1_CANAL_DEEP_IN_PELVIS)
FR1_CANAL_DEEP_IN_PELVIS = (0.0300, -0.0100, 0.0000)
# Exact fr1 mouth opening in SKEL_Head local space (+X=UP, +Y=FWD, +Z=LEFT)
# Measured from packs.rpf @ 0x45417010: FB_Teeth_Main_Top/Bot=(-0.0174, +0.0905, 0), FB_Tongue03=(-0.0157, +0.0756, 0)
FR1_MOUTH_IN_HEAD = (-0.0150, 0.0980, 0.0000)
FR1_THROAT_IN_HEAD = (-0.0160, 0.0300, 0.0000)
MR1_MOUTH_IN_HEAD = (-0.0150, 0.1020, 0.0000)


# ---------------------------------------------------------------------------
# Quaternion & Vector math (xyzw convention)
# ---------------------------------------------------------------------------

def q_norm(q):
    x, y, z, w = q
    n = math.sqrt(x * x + y * y + z * z + w * w)
    if n < 1e-12:
        return (0.0, 0.0, 0.0, 1.0)
    inv = 1.0 / n
    return (x * inv, y * inv, z * inv, w * inv)


def q_conj(q):
    return (-q[0], -q[1], -q[2], q[3])


def q_mul(a, b):
    ax, ay, az, aw = a
    bx, by, bz, bw = b
    return (
        aw * bx + ax * bw + ay * bz - az * by,
        aw * by - ax * bz + ay * bw + az * bx,
        aw * bz + ax * by - ay * bx + az * bw,
        aw * bw - ax * bx - ay * by - az * bz,
    )


def q_rot(q, v):
    x, y, z, w = q
    vx, vy, vz = v
    tx = 2.0 * (y * vz - z * vy)
    ty = 2.0 * (z * vx - x * vz)
    tz = 2.0 * (x * vy - y * vx)
    return (
        vx + w * tx + y * tz - z * ty,
        vy + w * ty + z * tx - x * tz,
        vz + w * tz + x * ty - y * tx,
    )


def q_slerp(a, b, t):
    dot = a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3]
    if dot < 0.0:
        b = (-b[0], -b[1], -b[2], -b[3])
        dot = -dot
    if dot > 0.9995:
        return q_norm((
            a[0] + (b[0] - a[0]) * t,
            a[1] + (b[1] - a[1]) * t,
            a[2] + (b[2] - a[2]) * t,
            a[3] + (b[3] - a[3]) * t,
        ))
    theta = math.acos(min(1.0, max(-1.0, dot)))
    sin_t = math.sin(theta)
    w0 = math.sin((1.0 - t) * theta) / sin_t
    w1 = math.sin(t * theta) / sin_t
    return q_norm((
        a[0] * w0 + b[0] * w1,
        a[1] * w0 + b[1] * w1,
        a[2] * w0 + b[2] * w1,
        a[3] * w0 + b[3] * w1,
    ))


def v_add(a, b):
    return (a[0] + b[0], a[1] + b[1], a[2] + b[2])


def v_sub(a, b):
    return (a[0] - b[0], a[1] - b[1], a[2] - b[2])


def v_scale(v, s):
    return (v[0] * s, v[1] * s, v[2] * s)


def v_dot(a, b):
    return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]


def v_cross(a, b):
    return (
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    )


def v_norm(v):
    n = math.sqrt(v[0] * v[0] + v[1] * v[1] + v[2] * v[2])
    if n < 1e-9:
        return (0.0, 0.0, 0.0)
    return (v[0] / n, v[1] / n, v[2] / n)


def q_axis_angle(ax, rad):
    s = math.sin(rad * 0.5)
    c = math.cos(rad * 0.5)
    return q_norm((ax[0] * s, ax[1] * s, ax[2] * s, c))


def make_ortho_basis(primary, hint):
    """Builds a right-handed 3x3 column basis [e1, e2, e3] from primary direction + secondary hint."""
    e1 = v_norm(primary)
    if v_dot(e1, e1) < 0.5:
        return None
    proj = v_sub(hint, v_scale(e1, v_dot(hint, e1)))
    if v_dot(proj, proj) < 1e-6:
        fallback = (0.0, 0.0, 1.0) if abs(e1[2]) < 0.9 else (1.0, 0.0, 0.0)
        proj = v_sub(fallback, v_scale(e1, v_dot(fallback, e1)))
    e2 = v_norm(proj)
    e3 = v_cross(e1, e2)
    return (e1, e2, e3)


def mat3_to_quat(m):
    """Converts a 3x3 rotation matrix (row-major tuple of 3 rows) to a unit quaternion (xyzw)."""
    m00, m01, m02 = m[0]
    m10, m11, m12 = m[1]
    m20, m21, m22 = m[2]
    tr = m00 + m11 + m22
    if tr > 0.0:
        s = math.sqrt(tr + 1.0) * 2.0
        w = 0.25 * s
        x = (m21 - m12) / s
        y = (m02 - m20) / s
        z = (m10 - m01) / s
    elif m00 > m11 and m00 > m22:
        s = math.sqrt(1.0 + m00 - m11 - m22) * 2.0
        w = (m21 - m12) / s
        x = 0.25 * s
        y = (m01 + m10) / s
        z = (m02 + m20) / s
    elif m11 > m22:
        s = math.sqrt(1.0 + m11 - m00 - m22) * 2.0
        w = (m02 - m20) / s
        x = (m01 + m10) / s
        y = 0.25 * s
        z = (m12 + m21) / s
    else:
        s = math.sqrt(1.0 + m22 - m00 - m11) * 2.0
        w = (m10 - m01) / s
        x = (m02 + m20) / s
        y = (m12 + m21) / s
        z = 0.25 * s
    return q_norm((x, y, z, w))


def rot_between_bases(basis_gta, basis_sky):
    """Exact rotation quaternion Q such that Q * basis_gta == basis_sky (R = M_sky @ M_gta^T)."""
    if basis_gta is None or basis_sky is None:
        return (0.0, 0.0, 0.0, 1.0)
    # Columns of M_gta are basis_gta[0..2]; columns of M_sky are basis_sky[0..2]
    # R[r][c] = sum_k M_sky[r][k] * M_gta[c][k] = sum_k basis_sky[k][r] * basis_gta[k][c]
    R = tuple(
        tuple(
            sum(basis_sky[k][r] * basis_gta[k][c] for k in range(3))
            for c in range(3)
        )
        for r in range(3)
    )
    return mat3_to_quat(R)


def align(p, a):
    return (p + a - 1) & ~(a - 1)


# ---------------------------------------------------------------------------
# Havok hk_2010.2.0-r1 64-bit Packfile Parser
# ---------------------------------------------------------------------------

def parse_hkx_packfile(data: bytes):
    m0, m1 = struct.unpack_from("<II", data, 0)
    if (m0, m1) != (0x57E0E057, 0x10C0C010):
        raise ValueError(f"Unsupported HKX magic: {m0:#x} {m1:#x} (expected Havok packfile)")
    ptr_sz = data[16]
    if ptr_sz != 8:
        raise ValueError(f"Expected 64-bit Skyrim SE HKX (ptr_sz=8), got ptr_sz={ptr_sz}")
    num_sec = struct.unpack_from("<i", data, 20)[0]
    secs = []
    for i in range(num_sec):
        pos = 0x40 + i * 0x30
        tag = data[pos : pos + 19].split(b"\0", 1)[0].decode("latin-1")
        vals = struct.unpack_from("<7I", data, pos + 20)
        secs.append((tag, *vals))
    cbase, dbase = secs[0][1], secs[2][1]
    dsec = secs[2]
    objs = []
    for off in range(dbase + dsec[4], dbase + dsec[5] - 11, 12):
        src, _sidx, noff = struct.unpack_from("<III", data, off)
        if src == 0xFFFFFFFF:
            break
        cname = data[cbase + noff : cbase + noff + 64].split(b"\0", 1)[0].decode("latin-1")
        objs.append((src, cname))
    lfix = {}
    for off in range(dbase + dsec[2], dbase + dsec[3] - 7, 8):
        src, dst = struct.unpack_from("<II", data, off)
        if src == 0xFFFFFFFF:
            break
        lfix[src] = dst
    return data[dbase : dbase + dsec[2]], objs, lfix


def load_skyrim_skeleton(hkx_path: str):
    data = open(hkx_path, "rb").read()
    db, objs, lfix = parse_hkx_packfile(data)
    sk_offs = [s for s, c in objs if c == "hkaSkeleton"]
    if not sk_offs:
        raise ValueError(f"{hkx_path}: no hkaSkeleton found")
    # Pick the largest hkaSkeleton (full character skeleton, not ragdoll)
    best = None
    for sk in sk_offs:
        cnt = struct.unpack_from("<i", db, sk + 48)[0]
        if best is None or cnt > best[0]:
            best = (cnt, sk)
    bon_cnt, sk = best
    par_off = lfix[sk + 24]
    bon_off = lfix[sk + 40]
    ref_off = lfix[sk + 56]
    parents = list(struct.unpack_from(f"<{bon_cnt}h", db, par_off))
    bones = []
    world_rot = []
    world_pos = []
    for i in range(bon_cnt):
        bo = lfix[bon_off + i * 16]
        nm = db[bo : bo + 80].split(b"\0", 1)[0].decode("latin-1")
        t = struct.unpack_from("<3f", db, ref_off + i * 48)
        q = q_norm(struct.unpack_from("<4f", db, ref_off + i * 48 + 16))
        p = parents[i]
        if p < 0:
            wr, wp = q, t
        else:
            wr = q_norm(q_mul(world_rot[p], q))
            rt = q_rot(world_rot[p], t)
            wp = (world_pos[p][0] + rt[0], world_pos[p][1] + rt[1], world_pos[p][2] + rt[2])
        world_rot.append(wr)
        world_pos.append(wp)
        bones.append({
            "idx": i,
            "name": nm,
            "parent": p,
            "local_pos": t,
            "local_rot": q,
            "world_pos": wp,
            "world_rot": wr,
        })
    name_to_idx = {b["name"]: b["idx"] for b in bones}
    return {"bones": bones, "name_to_idx": name_to_idx}


# ---------------------------------------------------------------------------
# Havok hkaSplineCompressedAnimation Decoder
# ---------------------------------------------------------------------------

QUAT_INFO = {
    0: (4, 4),   # POLAR32
    1: (5, 1),   # THREECOMP40
    2: (6, 2),   # THREECOMP48
    3: (3, 1),   # THREECOMP24
    4: (2, 2),   # STRAIGHT16
    5: (16, 4),  # UNCOMPRESSED
}


def unpack_quat(rq: int, buf: bytes, p: int):
    if rq == 1:  # THREECOMP40 (5 bytes)
        val = int.from_bytes(buf[p : p + 5], "little")
        f = 0.7071067811865475 / 2047.0
        c0 = ((val & 0xFFF) - 2047) * f
        c1 = (((val >> 12) & 0xFFF) - 2047) * f
        c2 = (((val >> 24) & 0xFFF) - 2047) * f
        shift = (val >> 36) & 3
        neg = (val >> 38) & 1
        rem = math.sqrt(max(0.0, 1.0 - c0 * c0 - c1 * c1 - c2 * c2))
        if neg:
            rem = -rem
        q = [0.0, 0.0, 0.0, 0.0]
        vals = (c0, c1, c2)
        vi = 0
        for i in range(4):
            if i == shift:
                q[i] = rem
            else:
                q[i] = vals[vi]
                vi += 1
        return q_norm(tuple(q))
    if rq == 2:  # THREECOMP48 (6 bytes)
        w0, w1, w2 = struct.unpack_from("<HHH", buf, p)
        shift = ((w1 >> 14) & 2) | ((w0 >> 15) & 1)
        neg = (w2 >> 15) & 1
        f = 0.7071067811865475 / 16383.0
        c0 = ((w0 & 0x7FFF) - 16383) * f
        c1 = ((w1 & 0x7FFF) - 16383) * f
        c2 = ((w2 & 0x7FFF) - 16383) * f
        rem = math.sqrt(max(0.0, 1.0 - c0 * c0 - c1 * c1 - c2 * c2))
        if neg:
            rem = -rem
        q = [0.0, 0.0, 0.0, 0.0]
        vals = (c0, c1, c2)
        vi = 0
        for i in range(4):
            if i == shift:
                q[i] = rem
            else:
                q[i] = vals[vi]
                vi += 1
        return q_norm(tuple(q))
    if rq == 5:  # UNCOMPRESSED (16 bytes)
        return q_norm(struct.unpack_from("<4f", buf, p))
    if rq == 0:  # POLAR32 (4 bytes)
        val = struct.unpack_from("<I", buf, p)[0]
        # 10-bit polar encoding fallback
        c0 = ((val & 0x3FF) - 511) * (0.70710678 / 511.0)
        c1 = (((val >> 10) & 0x3FF) - 511) * (0.70710678 / 511.0)
        c2 = (((val >> 20) & 0x3FF) - 511) * (0.70710678 / 511.0)
        rem = math.sqrt(max(0.0, 1.0 - c0 * c0 - c1 * c1 - c2 * c2))
        if (val >> 30) & 1:
            rem = -rem
        return q_norm((c0, c1, c2, rem))
    raise ValueError(f"Unsupported Havok rotation quantization type: {rq}")


def find_knot_span(degree: int, u: float, num_items: int, knots: bytes) -> int:
    # num_items = n (so there are n+1 control points: 0..n)
    if u >= knots[num_items + 1]:
        return num_items
    if u <= knots[degree]:
        return degree
    lo = degree
    hi = num_items + 1
    mid = (lo + hi) // 2
    while u < knots[mid] or u >= knots[mid + 1]:
        if u < knots[mid]:
            hi = mid
        else:
            lo = mid
        mid = (lo + hi) // 2
    return mid


def eval_bspline_basis(span: int, u: float, degree: int, knots: bytes):
    N = [0.0] * (degree + 1)
    left = [0.0] * (degree + 1)
    right = [0.0] * (degree + 1)
    N[0] = 1.0
    for j in range(1, degree + 1):
        left[j] = u - knots[span + 1 - j]
        right[j] = knots[span + j] - u
        saved = 0.0
        for r in range(j):
            denom = right[r + 1] + left[j - r]
            temp = (N[r] / denom) if denom > 1e-12 else 0.0
            N[r] = saved + right[r + 1] * temp
            saved = left[j - r] * temp
        N[j] = saved
    return N


def eval_spline_vec3(track_pos, u: float):
    kind = track_pos[0]
    if kind == "none":
        return None
    if kind == "static":
        return track_pos[1]
    # ("spline", num_items, degree, knots, ctrl_pts)
    _, ni, deg, knots, pts = track_pos
    span = find_knot_span(deg, u, ni, knots)
    basis = eval_bspline_basis(span, u, deg, knots)
    x = y = z = 0.0
    base = span - deg
    for j in range(deg + 1):
        b = basis[j]
        px, py, pz = pts[base + j]
        x += b * px
        y += b * py
        z += b * pz
    return (x, y, z)


def eval_spline_quat(track_rot, u: float):
    kind = track_rot[0]
    if kind == "none":
        return None
    if kind == "static":
        return track_rot[1]
    _, ni, deg, knots, pts = track_rot
    span = find_knot_span(deg, u, ni, knots)
    basis = eval_bspline_basis(span, u, deg, knots)
    base = span - deg
    # Ensure hemisphere consistency across active control points
    ref = pts[base]
    x = y = z = w = 0.0
    for j in range(deg + 1):
        b = basis[j]
        qx, qy, qz, qw = pts[base + j]
        if qx * ref[0] + qy * ref[1] + qz * ref[2] + qw * ref[3] < 0.0:
            qx, qy, qz, qw = -qx, -qy, -qz, -qw
        x += b * qx
        y += b * qy
        z += b * qz
        w += b * qw
    return q_norm((x, y, z, w))


def decode_hkx_animation(data: bytes):
    """
    Decode an `hkaSplineCompressedAnimation` into:
      {
        "duration": float,
        "fps": float,
        "num_frames": int,
        "track_names": [str, ...],
        "frames": [ { track_idx: (pos_or_None, rot_or_None), ... } ]
      }
    """
    db, objs, lfix = parse_hkx_packfile(data)
    an_offs = [s for s, c in objs if c == "hkaSplineCompressedAnimation"]
    if not an_offs:
        raise ValueError("No hkaSplineCompressedAnimation found in HKX")
    an = an_offs[0]
    duration = struct.unpack_from("<f", db, an + 0x14)[0]
    nt = struct.unpack_from("<i", db, an + 0x18)[0]
    ann_off = lfix.get(an + 0x28)
    ann_cnt = struct.unpack_from("<i", db, an + 0x30)[0]
    track_names = []
    if ann_off is not None and ann_cnt == nt:
        for i in range(nt):
            tno = lfix.get(ann_off + i * 24)
            if tno is not None:
                track_names.append(db[tno : tno + 80].split(b"\0", 1)[0].decode("latin-1"))
            else:
                track_names.append(f"track_{i}")
    else:
        track_names = [f"track_{i}" for i in range(nt)]

    nframes, nblocks, max_fpb, _mask_sz = struct.unpack_from("<4i", db, an + 0x38)
    frame_dur = struct.unpack_from("<f", db, an + 0x50)[0]
    fps = (1.0 / frame_dur) if frame_dur > 1e-6 else 30.0
    bo_off = lfix[an + 0x58]
    bo_cnt = struct.unpack_from("<i", db, an + 0x60)[0]
    block_offs = struct.unpack_from(f"<{bo_cnt}I", db, bo_off)
    m_data_off = lfix[an + 0x98]
    m_data_sz = struct.unpack_from("<i", db, an + 0xA0)[0]
    buf = db[m_data_off : m_data_off + m_data_sz]

    # Parse all blocks
    blocks = []
    for b in range(nblocks):
        p = block_offs[b]
        masks = [struct.unpack_from("<4B", buf, p + i * 4) for i in range(nt)]
        p += align(nt * 4, 4)
        b_tracks = []
        for qt, pm, rm, sm in masks:
            pq = qt & 3
            rq = (qt >> 2) & 0xF
            sq = (qt >> 6) & 3

            # --- Position ---
            if pm & 0x70:
                ni, deg = struct.unpack_from("<HB", buf, p)
                p += 3
                klen = ni + deg + 2
                knots = buf[p : p + klen]
                p += klen
                p = align(p, 4)
                axis_info = []
                for c in range(3):
                    if pm & (0x10 << c):
                        mn, mx = struct.unpack_from("<ff", buf, p)
                        p += 8
                        axis_info.append(("spline", mn, mx))
                    elif pm & (0x01 << c):
                        sv = struct.unpack_from("<f", buf, p)[0]
                        p += 4
                        axis_info.append(("static", sv))
                    else:
                        axis_info.append(("zero", 0.0))
                denom = 255.0 if pq == 0 else 65535.0
                fmt = "<B" if pq == 0 else "<H"
                step = 1 if pq == 0 else 2
                pts = []
                for _ in range(ni + 1):
                    v = [0.0, 0.0, 0.0]
                    for c in range(3):
                        ai = axis_info[c]
                        if ai[0] == "spline":
                            raw = struct.unpack_from(fmt, buf, p)[0]
                            p += step
                            v[c] = ai[1] + (ai[2] - ai[1]) * (raw / denom)
                        elif ai[0] == "static":
                            v[c] = ai[1]
                    pts.append((v[0], v[1], v[2]))
                p = align(p, 4)
                pos_tr = ("spline", ni, deg, knots, pts)
            elif pm & 0x07:
                v = [0.0, 0.0, 0.0]
                for c in range(3):
                    if pm & (0x01 << c):
                        v[c] = struct.unpack_from("<f", buf, p)[0]
                        p += 4
                p = align(p, 4)
                pos_tr = ("static", (v[0], v[1], v[2]))
            else:
                pos_tr = ("none",)

            # --- Rotation ---
            qsz, qal = QUAT_INFO[rq]
            if rm & 0xF0:
                ni, deg = struct.unpack_from("<HB", buf, p)
                p += 3
                klen = ni + deg + 2
                knots = buf[p : p + klen]
                p += klen
                p = align(p, qal)
                pts = []
                for _ in range(ni + 1):
                    pts.append(unpack_quat(rq, buf, p))
                    p += qsz
                p = align(p, 4)
                rot_tr = ("spline", ni, deg, knots, pts)
            elif rm & 0x0F:
                p = align(p, qal)
                q0 = unpack_quat(rq, buf, p)
                p += qsz
                p = align(p, 4)
                rot_tr = ("static", q0)
            else:
                rot_tr = ("none",)

            # --- Scale (skip past it) ---
            if sm & 0x70:
                ni, deg = struct.unpack_from("<HB", buf, p)
                p += 3 + ni + deg + 2
                p = align(p, 4)
                scnt = 0
                for c in range(3):
                    if sm & (0x10 << c):
                        p += 8
                        scnt += 1
                    elif sm & (0x01 << c):
                        p += 4
                p += (ni + 1) * scnt * (1 if sq == 0 else 2)
                p = align(p, 4)
            elif sm & 0x07:
                for c in range(3):
                    if sm & (0x01 << c):
                        p += 4
                p = align(p, 4)

            b_tracks.append((pos_tr, rot_tr))
        blocks.append(b_tracks)

    # Sample every frame
    frames = []
    for f in range(nframes):
        b_idx = min(nblocks - 1, f // (max_fpb - 1)) if max_fpb > 1 else 0
        u = float(f - b_idx * (max_fpb - 1))
        bt = blocks[b_idx]
        frame_pose = []
        for pos_tr, rot_tr in bt:
            pos = eval_spline_vec3(pos_tr, u)
            rot = eval_spline_quat(rot_tr, u)
            frame_pose.append((pos, rot))
        frames.append(frame_pose)

    return {
        "duration": duration,
        "fps": fps,
        "num_frames": nframes,
        "track_names": track_names,
        "frames": frames,
    }


# ---------------------------------------------------------------------------
# Skyrim XPMSSE -> GTA 6 (mr1/fr1) Exact World-Space Retargeting
# ---------------------------------------------------------------------------

# Each entry: GTA 6 SKEL_* bone -> either a single Skyrim bone name,
# or a tuple (sky_bone_a, sky_bone_b, blend_t) for smoothly distributing Skyrim's
# 3-bone spine / 1-bone neck across GTA 6's 7-bone spine / 3-bone neck.
GTA6_TO_SKYRIM_MAP = {
    "SKEL_ROOT": "NPC COM [COM ]",
    "SKEL_Pelvis": "NPC Pelvis [Pelv]",
    "SKEL_Spine_Root": ("NPC COM [COM ]", "NPC Spine [Spn0]", 0.5),
    "SKEL_Spine0": "NPC Spine [Spn0]",
    "SKEL_Spine1": ("NPC Spine [Spn0]", "NPC Spine1 [Spn1]", 0.5),
    "SKEL_Spine2": "NPC Spine1 [Spn1]",
    "SKEL_Spine3": ("NPC Spine1 [Spn1]", "NPC Spine2 [Spn2]", 0.35),
    "SKEL_Spine4": ("NPC Spine1 [Spn1]", "NPC Spine2 [Spn2]", 0.70),
    "SKEL_Spine5": "NPC Spine2 [Spn2]",
    "SKEL_Spine6": "NPC Spine2 [Spn2]",
    "SKEL_Neck0": ("NPC Spine2 [Spn2]", "NPC Neck [Neck]", 0.5),
    "SKEL_Neck1": "NPC Neck [Neck]",
    "SKEL_Neck2": "NPC Neck [Neck]",
    "SKEL_Head": "NPC Head [Head]",
    "SKEL_L_Clavicle": "NPC L Clavicle [LClv]",
    "SKEL_L_UpperArm": "NPC L UpperArm [LUar]",
    "SKEL_L_Forearm": "NPC L Forearm [LLar]",
    "SKEL_L_Hand": "NPC L Hand [LHnd]",
    "SKEL_R_Clavicle": "NPC R Clavicle [RClv]",
    "SKEL_R_UpperArm": "NPC R UpperArm [RUar]",
    "SKEL_R_Forearm": "NPC R Forearm [RLar]",
    "SKEL_R_Hand": "NPC R Hand [RHnd]",
    "SKEL_L_Thigh": "NPC L Thigh [LThg]",
    "SKEL_L_Calf": "NPC L Calf [LClf]",
    "SKEL_L_Foot": "NPC L Foot [Lft ]",
    "SKEL_L_Toe0": "NPC L Toe0 [LToe]",
    "SKEL_R_Thigh": "NPC R Thigh [RThg]",
    "SKEL_R_Calf": "NPC R Calf [RClf]",
    "SKEL_R_Foot": "NPC R Foot [Rft ]",
    "SKEL_R_Toe0": "NPC R Toe0 [RToe]",
}

# Add all 30 animated finger joints with exact anatomical correspondence:
# - Thumb (Finger0): 3 segments (00, 01, 02) map 1:1 to Skyrim Finger00, 01, 02.
# - Index/Middle/Ring/Pinky (Finger1..4): GTA 6 `*0` is the palm METACARPAL (must stay at bind pose!),
#   while `*1`, `*2`, `*3` are proximal/middle/distal phalanges matching Skyrim `*0`, `*1`, `*2`!
GTA6_LOCKED_BIND_BONES = set()
for _side in ("L", "R"):
    GTA6_LOCKED_BIND_BONES.add(f"SKEL_{_side}_Toe10")
    GTA6_LOCKED_BIND_BONES.add(f"SKEL_{_side}_Toe20")
    for _seg in range(3):
        GTA6_TO_SKYRIM_MAP[f"SKEL_{_side}_Finger0{_seg}"] = f"NPC {_side} Finger0{_seg} [{_side}F0{_seg}]"
    for _fi in range(1, 5):
        GTA6_LOCKED_BIND_BONES.add(f"SKEL_{_side}_Finger{_fi}0")
        GTA6_TO_SKYRIM_MAP[f"SKEL_{_side}_Finger{_fi}1"] = f"NPC {_side} Finger{_fi}0 [{_side}F{_fi}0]"
        GTA6_TO_SKYRIM_MAP[f"SKEL_{_side}_Finger{_fi}2"] = f"NPC {_side} Finger{_fi}1 [{_side}F{_fi}1]"
        GTA6_TO_SKYRIM_MAP[f"SKEL_{_side}_Finger{_fi}3"] = f"NPC {_side} Finger{_fi}2 [{_side}F{_fi}2]"


def compute_rest_pose_corrections(sky_skel: dict, gta_bind: dict) -> dict:
    """
    Computes exact world-space rest-pose alignment quaternions `Q_corr[gname]` so that
    at Skyrim rest pose, GTA 6's arms, forearms, wrists, palms, fingers, and feet match
    Skyrim's exact anatomical world directions & palm twist (0.0 deg rest-pose error!).
    """
    sbones = sky_skel["bones"]
    sidx = sky_skel["name_to_idx"]

    def spos(name):
        b = sbones[sidx[name]]
        sx, sy, sz = b["world_pos"]
        return (-sx * SKYRIM_SCALE, -sy * SKYRIM_SCALE, sz * SKYRIM_SCALE + GTA6_FLOOR_Z)

    def gpos(name):
        return tuple(gta_bind[name]["world_pos"])

    corr = {}
    for side in ("L", "R"):
        s_clv = spos(f"NPC {side} Clavicle [{side}Clv]")
        s_uar = spos(f"NPC {side} UpperArm [{side}Uar]")
        s_lar = spos(f"NPC {side} Forearm [{side}Lar]")
        s_hnd = spos(f"NPC {side} Hand [{side}Hnd]")
        s_f10 = spos(f"NPC {side} Finger10 [{side}F10]")
        s_f20 = spos(f"NPC {side} Finger20 [{side}F20]")
        s_f40 = spos(f"NPC {side} Finger40 [{side}F40]")

        g_clv = gpos(f"SKEL_{side}_Clavicle")
        g_uar = gpos(f"SKEL_{side}_UpperArm")
        g_lar = gpos(f"SKEL_{side}_Forearm")
        g_hnd = gpos(f"SKEL_{side}_Hand")
        g_f11 = gpos(f"SKEL_{side}_Finger11")
        g_f21 = gpos(f"SKEL_{side}_Finger21")
        g_f41 = gpos(f"SKEL_{side}_Finger41")

        # Palm width & normal (index -> pinky across knuckles)
        s_palm_w = v_sub(s_f10, s_f40)
        g_palm_w = v_sub(g_f11, g_f41)
        s_palm_n = v_norm(v_cross(v_sub(s_f10, s_hnd), v_sub(s_f40, s_hnd)))
        g_palm_n = v_norm(v_cross(v_sub(g_f11, g_hnd), v_sub(g_f41, g_hnd)))

        # Clavicle
        corr[f"SKEL_{side}_Clavicle"] = rot_between_bases(
            make_ortho_basis(v_sub(g_uar, g_clv), (0.0, 0.0, 1.0)),
            make_ortho_basis(v_sub(s_uar, s_clv), (0.0, 0.0, 1.0)),
        )
        # UpperArm (primary = shoulder->elbow, hint = elbow->wrist gives exact elbow bend plane!)
        corr[f"SKEL_{side}_UpperArm"] = rot_between_bases(
            make_ortho_basis(v_sub(g_lar, g_uar), v_sub(g_hnd, g_lar)),
            make_ortho_basis(v_sub(s_lar, s_uar), v_sub(s_hnd, s_lar)),
        )
        # Forearm (primary = elbow->wrist, hint = palm normal aligns forearm pronation/supination!)
        corr[f"SKEL_{side}_Forearm"] = rot_between_bases(
            make_ortho_basis(v_sub(g_hnd, g_lar), g_palm_n),
            make_ortho_basis(v_sub(s_hnd, s_lar), s_palm_n),
        )
        # Hand (primary = wrist->middle knuckle, hint = index->pinky knuckle gives 0 deg wrist & palm twist!)
        corr[f"SKEL_{side}_Hand"] = rot_between_bases(
            make_ortho_basis(v_sub(g_f21, g_hnd), g_palm_w),
            make_ortho_basis(v_sub(s_f20, s_hnd), s_palm_w),
        )

        # Thumb (00, 01, 02)
        s_t0 = spos(f"NPC {side} Finger00 [{side}F00]")
        s_t1 = spos(f"NPC {side} Finger01 [{side}F01]")
        s_t2 = spos(f"NPC {side} Finger02 [{side}F02]")
        g_t0 = gpos(f"SKEL_{side}_Finger00")
        g_t1 = gpos(f"SKEL_{side}_Finger01")
        g_t2 = gpos(f"SKEL_{side}_Finger02")
        q_t0 = rot_between_bases(make_ortho_basis(v_sub(g_t1, g_t0), g_palm_n), make_ortho_basis(v_sub(s_t1, s_t0), s_palm_n))
        q_t1 = rot_between_bases(make_ortho_basis(v_sub(g_t2, g_t1), g_palm_n), make_ortho_basis(v_sub(s_t2, s_t1), s_palm_n))
        corr[f"SKEL_{side}_Finger00"] = q_t0
        corr[f"SKEL_{side}_Finger01"] = q_t1
        corr[f"SKEL_{side}_Finger02"] = q_t1

        # Fingers 1..4 (knuckle *1, mid *2, tip *3)
        for fi in range(1, 5):
            s0 = spos(f"NPC {side} Finger{fi}0 [{side}F{fi}0]")
            s1 = spos(f"NPC {side} Finger{fi}1 [{side}F{fi}1]")
            s2 = spos(f"NPC {side} Finger{fi}2 [{side}F{fi}2]")
            g1 = gpos(f"SKEL_{side}_Finger{fi}1")
            g2 = gpos(f"SKEL_{side}_Finger{fi}2")
            g3 = gpos(f"SKEL_{side}_Finger{fi}3")
            q1 = rot_between_bases(make_ortho_basis(v_sub(g2, g1), g_palm_n), make_ortho_basis(v_sub(s1, s0), s_palm_n))
            q2 = rot_between_bases(make_ortho_basis(v_sub(g3, g2), g_palm_n), make_ortho_basis(v_sub(s2, s1), s_palm_n))
            corr[f"SKEL_{side}_Finger{fi}1"] = q1
            corr[f"SKEL_{side}_Finger{fi}2"] = q2
            corr[f"SKEL_{side}_Finger{fi}3"] = q2

        # Legs & Feet (Thigh, Calf, Foot, Toe0)
        s_thg = spos(f"NPC {side} Thigh [{side}Thg]")
        s_clf = spos(f"NPC {side} Calf [{side}Clf]")
        s_ft  = spos(f"NPC {side} Foot [{side}ft ]")
        s_toe = spos(f"NPC {side} Toe0 [{side}Toe]")
        g_thg = gpos(f"SKEL_{side}_Thigh")
        g_clf = gpos(f"SKEL_{side}_Calf")
        g_ft  = gpos(f"SKEL_{side}_Foot")
        g_toe = gpos(f"SKEL_{side}_Toe0")
        corr[f"SKEL_{side}_Thigh"] = rot_between_bases(
            make_ortho_basis(v_sub(g_clf, g_thg), (0.0, -1.0, 0.0)),
            make_ortho_basis(v_sub(s_clf, s_thg), (0.0, -1.0, 0.0)),
        )
        corr[f"SKEL_{side}_Calf"] = rot_between_bases(
            make_ortho_basis(v_sub(g_ft, g_clf), (0.0, -1.0, 0.0)),
            make_ortho_basis(v_sub(s_ft, s_clf), (0.0, -1.0, 0.0)),
        )
        # Both Skyrim and GTA 6 bind poses already have flat soles on the ground facing forward;
        # matching the raw ankle->toe bone vector would inject a bogus ~12 deg downward tiptoe pitch
        # and ~14 deg outward splay because Skyrim's ankle joint sits higher above the floor.
        corr[f"SKEL_{side}_Foot"] = (0.0, 0.0, 0.0, 1.0)
        corr[f"SKEL_{side}_Toe0"] = (0.0, 0.0, 0.0, 1.0)

    return corr


def retarget_hkx_to_actor_clip(
    hkx_bytes: bytes,
    sky_skel: dict,
    gta_bind: dict,
    rig_kind: int,
    target_fps: float = 30.0,
    z_floor_shift: float = 0.0,
):
    anim = decode_hkx_animation(hkx_bytes)
    nframes = anim["num_frames"]
    sbones = sky_skel["bones"]
    sname_to_idx = sky_skel["name_to_idx"]

    # Map track index -> skyrim bone index by annotation name (fallback to direct index)
    bone_to_track = {}
    for ti, tnm in enumerate(anim["track_names"]):
        bi = sname_to_idx.get(tnm)
        if bi is not None:
            bone_to_track[bi] = ti
        elif ti < len(sbones):
            bone_to_track[ti] = ti

    # Pre-sort GTA 6 mapped + locked-metacarpal bones in parent-before-child order
    all_gta_names = [g for g in GTA6_TO_SKYRIM_MAP if g in gta_bind] + [
        g for g in GTA6_LOCKED_BIND_BONES if g in gta_bind
    ]
    ordered_gta = sorted(all_gta_names, key=lambda g: gta_bind[g]["idx"])
    rest_corr = compute_rest_pose_corrections(sky_skel, gta_bind)

    # Pre-allocate per-bone output tracks
    rot_tracks = {g: [] for g in ordered_gta}
    root_trans_track = []

    com_idx = sname_to_idx["NPC COM [COM ]"]
    c_q = Q_SKYRIM_TO_GTA6
    c_q_inv = q_conj(c_q)

    # For diagnostics on frame 0
    diag = {}

    for fi in range(nframes):
        fp = anim["frames"][fi]
        # 1. Compose Skyrim animated world-space transforms for all skeleton bones
        s_wrot = [None] * len(sbones)
        s_wpos = [None] * len(sbones)
        for bi, b in enumerate(sbones):
            ti = bone_to_track.get(bi)
            if ti is not None:
                ap, ar = fp[ti]
            else:
                ap, ar = None, None
            lp = ap if ap is not None else b["local_pos"]
            lr = ar if ar is not None else b["local_rot"]
            p = b["parent"]
            if p < 0:
                s_wrot[bi] = lr
                s_wpos[bi] = lp
            else:
                s_wrot[bi] = q_norm(q_mul(s_wrot[p], lr))
                rt = q_rot(s_wrot[p], lp)
                s_wpos[bi] = (s_wpos[p][0] + rt[0], s_wpos[p][1] + rt[1], s_wpos[p][2] + rt[2])

        # 2. Compute world-space rotation delta for every Skyrim bone (mapped into GTA 6 world frame)
        def sky_delta_in_gta(sname: str):
            bi = sname_to_idx.get(sname)
            if bi is None:
                return (0.0, 0.0, 0.0, 1.0)
            # Delta_S_world = R_S_anim * conj(R_S_rest)
            ds = q_mul(s_wrot[bi], q_conj(sbones[bi]["world_rot"]))
            # Conjugate by C = Rz(180) to move delta rotation into GTA 6 world frame
            return q_norm(q_mul(q_mul(c_q, ds), c_q_inv))

        # 3. Root position: Skyrim COM world pos -> GTA 6 SKEL_ROOT local pos
        sx, sy, sz = s_wpos[com_idx]
        gx = -sx * SKYRIM_SCALE
        gy = -sy * SKYRIM_SCALE
        gz = sz * SKYRIM_SCALE + GTA6_FLOOR_Z + z_floor_shift
        root_trans_track.append((gx, gy, gz))

        # 4. Compute GTA 6 world & local rotations top-down along GTA 6's exact parent hierarchy
        g_wrot = {}
        for gname in ordered_gta:
            if gname in GTA6_LOCKED_BIND_BONES:
                # Keep GTA 6 palm metacarpals at their exact bind local rotation relative to SKEL_*_Hand
                local_q = q_norm(tuple(gta_bind[gname]["local_rot"]))
                pname = gta_bind[gname]["parent"]
                parent_w = g_wrot.get(pname, tuple(gta_bind[pname]["world_rot"])) if pname else (0.0, 0.0, 0.0, 1.0)
                g_wrot[gname] = q_norm(q_mul(parent_w, local_q))
                rot_tracks[gname].append(local_q)
                continue

            spec = GTA6_TO_SKYRIM_MAP[gname]
            if isinstance(spec, tuple):
                d0 = sky_delta_in_gta(spec[0])
                d1 = sky_delta_in_gta(spec[1])
                delta_g = q_slerp(d0, d1, spec[2])
            else:
                delta_g = sky_delta_in_gta(spec)

            g_rest_w = tuple(gta_bind[gname]["world_rot"])
            q_corr = rest_corr.get(gname, (0.0, 0.0, 0.0, 1.0))
            target_w = q_norm(q_mul(delta_g, q_mul(q_corr, g_rest_w)))
            g_wrot[gname] = target_w

            pname = gta_bind[gname]["parent"]
            if pname is None:
                local_q = target_w
            else:
                parent_w = g_wrot.get(pname)
                if parent_w is None:
                    parent_w = tuple(gta_bind[pname]["world_rot"])
                local_q = q_norm(q_mul(q_conj(parent_w), target_w))
            rot_tracks[gname].append(local_q)

        if fi == 0:
            head_bi = sname_to_idx["NPC Head [Head]"]
            lf_bi = sname_to_idx["NPC L Foot [Lft ]"]
            diag = {
                "com_m": (round(gx, 3), round(gy, 3), round(gz, 3)),
                "head_m": (
                    round(-s_wpos[head_bi][0] * SKYRIM_SCALE, 3),
                    round(-s_wpos[head_bi][1] * SKYRIM_SCALE, 3),
                    round(s_wpos[head_bi][2] * SKYRIM_SCALE + GTA6_FLOOR_Z + z_floor_shift, 3),
                ),
                "lfoot_m": (
                    round(-s_wpos[lf_bi][0] * SKYRIM_SCALE, 3),
                    round(-s_wpos[lf_bi][1] * SKYRIM_SCALE, 3),
                    round(s_wpos[lf_bi][2] * SKYRIM_SCALE + GTA6_FLOOR_Z + z_floor_shift, 3),
                ),
            }

    tracks = []
    zero_trans = [(0.0, 0.0, 0.0)] * nframes
    for gname in ordered_gta:
        entry = {"bone_hash": gname, "rot": rot_tracks[gname]}
        if gname == "SKEL_ROOT":
            entry["trans"] = root_trans_track
        elif gname in ("SKEL_Pelvis", "SKEL_Spine_Root"):
            entry["trans"] = zero_trans
        tracks.append(entry)

    return {
        "fps": anim["fps"],
        "frame_count": nframes,
        "duration": anim["duration"],
        "actor": {
            "rig_kind": rig_kind,
            "root_offset": (0.0, 0.0, 0.0),
            "root_yaw": 0.0,
            "tracks": tracks,
        },
        "diag": diag,
    }


def eval_gta6_fk_frame(actor_dict: dict, gta_bind: dict, frame_idx: int) -> dict:
    """Exact mirror of `skeleton.rs`: evaluates world (pos, rot) of all bind bones at `frame_idx`."""
    track_map = {}
    for tr in actor_dict["tracks"]:
        bname = tr["bone_hash"] if isinstance(tr["bone_hash"], str) else None
        if bname:
            track_map[bname] = tr

    # Extract SKEL_ROOT relative motion transferred onto SKEL_Pelvis & SKEL_Spine_Root (matches skeleton.rs!)
    root_q_rel = (0.0, 0.0, 0.0, 1.0)
    root_t_rel = (0.0, 0.0, 0.0)
    if "SKEL_ROOT" in track_map:
        qd = q_norm(tuple(gta_bind["SKEL_ROOT"]["local_rot"]))
        td = tuple(gta_bind["SKEL_ROOT"]["local_pos"])
        tr = track_map["SKEL_ROOT"]
        qa = q_norm(tr["rot"][frame_idx]) if tr.get("rot") else qd
        ta = tr["trans"][frame_idx] if tr.get("trans") else td
        qdi = q_conj(qd)
        root_q_rel = q_norm(q_mul(qdi, qa))
        root_t_rel = q_rot(qdi, v_sub(ta, td))

    cache = {}

    def solve(nm: str):
        if nm in cache:
            return cache[nm]
        bd = gta_bind[nm]
        qd = q_norm(tuple(bd["local_rot"]))
        td = tuple(bd["local_pos"])
        if nm == "SKEL_ROOT":
            lq, lt = qd, td
        elif nm in track_map:
            tr = track_map[nm]
            qb = q_norm(tr["rot"][frame_idx]) if tr.get("rot") else qd
            tb = tr["trans"][frame_idx] if tr.get("trans") else td
            if nm in ("SKEL_Pelvis", "SKEL_Spine_Root"):
                lq = q_norm(q_mul(root_q_rel, qb))
                lt = v_add(root_t_rel, q_rot(root_q_rel, tb))
            else:
                lq, lt = qb, tb
        else:
            lq, lt = qd, td

        p = bd.get("parent")
        if p is None or p not in gta_bind:
            res = (lt, lq)
        else:
            pt, pq = solve(p)
            res = (v_add(pt, q_rot(pq, lt)), q_norm(q_mul(pq, lq)))
        cache[nm] = res
        return res

    for nm in (
        "SKEL_Pelvis", "SKEL_Spine2", "SKEL_Spine4", "SKEL_Head",
        "SKEL_L_Foot", "SKEL_R_Foot", "SKEL_L_Toe0", "SKEL_R_Toe0",
        "SKEL_L_Calf", "SKEL_R_Calf", "SKEL_L_Hand", "SKEL_R_Hand",
    ):
        if nm in gta_bind:
            solve(nm)
    return cache


def eval_penis_chain(pelv_pos, pelv_rot, bend_deg: float):
    """Exact mirror of `skeleton.rs` penis chain using core_restofworld.rpf@0xb23010 bind data."""
    pq, pt, ps = pelv_rot, pelv_pos, (1.0, 1.0, 1.0)
    base_p = None
    tip_p = None
    for nm, lpos, lrot, lift_deg, sc, takes_bend in PENIS_BIND:
        deg = lift_deg + (bend_deg if takes_bend else 0.0)
        lq = q_norm(q_mul(lrot, q_axis_angle((0.0, 0.0, 1.0), math.radians(deg))))
        scaled_lt = (ps[0] * lpos[0], ps[1] * lpos[1], ps[2] * lpos[2])
        ot = v_add(pt, q_rot(pq, scaled_lt))
        oq = q_norm(q_mul(pq, lq))
        os_ = (ps[0] * sc[0], ps[1] * sc[1], ps[2] * sc[2])
        if nm == "MH_C_PenisBase":
            base_p = ot
        tip_p = ot
        pq, pt, ps = oq, ot, os_
    return base_p, tip_p


def solve_stage_alignment(actor0: dict, actor1: dict, gta_mr1: dict, gta_fr1: dict, fc: int, mode: str, ground_mode: str = "both"):
    """
    Computes exact `(actor0_offset, actor1_offset, penis_bend_deg, summary)` using exact GTA 6 FK
    on the REAL `MH_C_PenisBase..Tip` shaft and REAL `bodygenitalsgen_fr1_008` / `FB_Jaw` landmarks.
    """
    sample_frames = sorted(set(int(round(i * (fc - 1) / 11.0)) for i in range(12))) if fc > 1 else [0]
    fk0 = [eval_gta6_fk_frame(actor0, gta_mr1, fi) for fi in sample_frames]
    fk1 = [eval_gta6_fk_frame(actor1, gta_fr1, fi) for fi in sample_frames]

    support_bones = ("SKEL_L_Foot", "SKEL_R_Foot", "SKEL_L_Toe0", "SKEL_R_Toe0", "SKEL_L_Calf", "SKEL_R_Calf", "SKEL_Pelvis", "SKEL_Spine2")
    m_min_z = min(f0[bn][0][2] for f0 in fk0 for bn in support_bones if bn in f0)
    f_min_z = min(f1[bn][0][2] for f1 in fk1 for bn in support_bones if bn in f1)
    floor_tgt = GTA6_FLOOR_Z + 0.015

    # 1) Ground primary actor(s) onto the floor BEFORE contact alignment so Jason's longer legs
    #    never sit 13 cm below Mandy's knees and neither actor sinks underground.
    off0 = [0.0, 0.0, 0.0]
    off1 = [0.0, 0.0, 0.0]
    if ground_mode == "both":
        off0[2] = floor_tgt - m_min_z
        off1[2] = floor_tgt - f_min_z
    elif ground_mode == "actor0":
        off0[2] = floor_tgt - m_min_z
        off1[2] = off0[2]
    elif ground_mode == "actor1":
        off1[2] = floor_tgt - f_min_z
        off0[2] = off1[2]

    best_bend = 0.0
    if mode == "vaginal":
        # 2) Pick penis_bend_deg in [-18..+14] aligning penis shaft (base->tip) with Mandy's vaginal canal
        best_score = -1e9
        for cand in range(-18, 15, 2):
            score = 0.0
            for f0, f1 in zip(fk0, fk1):
                p0, q0 = f0["SKEL_Pelvis"]
                p1, q1 = f1["SKEL_Pelvis"]
                pb, pt = eval_penis_chain(p0, q0, float(cand))
                shaft_dir = v_norm(v_sub(pt, pb))
                vag_p = v_add(p1, q_rot(q1, FR1_VAGINA_IN_PELVIS))
                deep_p = v_add(p1, q_rot(q1, FR1_CANAL_DEEP_IN_PELVIS))
                canal_dir = v_norm(v_sub(deep_p, vag_p))
                score += v_dot(shaft_dir, canal_dir)
            score -= abs(cand) * 0.012
            if score > best_score:
                best_score = score
                best_bend = float(cand)

        # 3) Compute mean delta from Mandy's real vaginal entrance onto Jason's erect shaft (35% from base -> tip)
        dx = dy = dz = 0.0
        for f0, f1 in zip(fk0, fk1):
            p0, q0 = f0["SKEL_Pelvis"]
            p1, q1 = f1["SKEL_Pelvis"]
            pb, pt = eval_penis_chain(v_add(p0, tuple(off0)), q0, best_bend)
            shaft_contact = v_add(pb, v_scale(v_sub(pt, pb), 0.35))
            vag_p = v_add(v_add(p1, tuple(off1)), q_rot(q1, FR1_VAGINA_IN_PELVIS))
            d = v_sub(shaft_contact, vag_p)
            dx += d[0]; dy += d[1]; dz += d[2]
        n = float(len(sample_frames))
        dx /= n; dy /= n; dz /= n
        if ground_mode == "actor1":
            # Mandy lies on ground -> move Jason onto Mandy's vagina!
            off0[0] -= max(-0.20, min(0.20, dx))
            off0[1] -= max(-0.20, min(0.20, dy))
            off0[2] -= max(-0.14, min(0.14, dz))
        else:
            # Move Mandy onto Jason's shaft, clamping Z gently if both are grounded
            off1[0] += max(-0.20, min(0.20, dx))
            off1[1] += max(-0.20, min(0.20, dy))
            z_lim = 0.06 if ground_mode == "both" else 0.14
            off1[2] += max(-z_lim, min(z_lim, dz))

    elif mode == "oral":
        # Align shaft straight into Mandy's mouth/throat
        best_score = -1e9
        for cand in range(-14, 13, 2):
            score = 0.0
            for f0, f1 in zip(fk0, fk1):
                p0, q0 = f0["SKEL_Pelvis"]
                h1, qh1 = f1["SKEL_Head"]
                pb, pt = eval_penis_chain(p0, q0, float(cand))
                shaft_dir = v_norm(v_sub(pt, pb))
                mouth_p = v_add(h1, q_rot(qh1, FR1_MOUTH_IN_HEAD))
                throat_p = v_add(h1, q_rot(qh1, FR1_THROAT_IN_HEAD))
                oral_dir = v_norm(v_sub(throat_p, mouth_p))
                score += v_dot(shaft_dir, oral_dir)
            score -= abs(cand) * 0.012
            if score > best_score:
                best_score = score
                best_bend = float(cand)

        dx = dy = dz = 0.0
        for f0, f1 in zip(fk0, fk1):
            p0, q0 = f0["SKEL_Pelvis"]
            h1, qh1 = f1["SKEL_Head"]
            pb, pt = eval_penis_chain(v_add(p0, tuple(off0)), q0, best_bend)
            shaft_contact = v_add(pb, v_scale(v_sub(pt, pb), 0.50))
            mouth_p = v_add(v_add(h1, tuple(off1)), q_rot(qh1, FR1_MOUTH_IN_HEAD))
            d = v_sub(shaft_contact, mouth_p)
            dx += d[0]; dy += d[1]; dz += d[2]
        n = float(len(sample_frames))
        off1[0] += max(-0.20, min(0.20, dx / n))
        off1[1] += max(-0.20, min(0.20, dy / n))
        off1[2] += max(-0.06, min(0.08, dz / n))

    elif mode == "cunnilingus":
        dx = dy = dz = 0.0
        for f0, f1 in zip(fk0, fk1):
            h0, qh0 = f0["SKEL_Head"]
            p1, q1 = f1["SKEL_Pelvis"]
            j_mouth = v_add(v_add(h0, tuple(off0)), q_rot(qh0, MR1_MOUTH_IN_HEAD))
            vag_p = v_add(v_add(p1, tuple(off1)), q_rot(q1, FR1_VAGINA_IN_PELVIS))
            d = v_sub(vag_p, j_mouth)
            dx += d[0]; dy += d[1]; dz += d[2]
        n = float(len(sample_frames))
        off0[0] += max(-0.18, min(0.18, dx / n))
        off0[1] += max(-0.18, min(0.18, dy / n))
        off0[2] += max(-0.08, min(0.08, dz / n))

    elif mode == "kiss":
        dx = dy = dz = 0.0
        for f0, f1 in zip(fk0, fk1):
            h0, qh0 = f0["SKEL_Head"]
            h1, qh1 = f1["SKEL_Head"]
            j_mouth = v_add(v_add(h0, tuple(off0)), q_rot(qh0, MR1_MOUTH_IN_HEAD))
            m_mouth = v_add(v_add(h1, tuple(off1)), q_rot(qh1, FR1_MOUTH_IN_HEAD))
            d = v_sub(j_mouth, m_mouth)
            dx += d[0]; dy += d[1]; dz += d[2]
        n = float(len(sample_frames))
        off1[0] += max(-0.15, min(0.15, dx / n))
        off1[1] += max(-0.15, min(0.15, dy / n))
        off1[2] += max(-0.03, min(0.05, dz / n))

    # Final safety pass: ensure neither actor ever sinks below floor_tgt - 0.04m
    final_m_min = m_min_z + off0[2]
    final_f_min = f_min_z + off1[2]
    lowest = min(final_m_min, final_f_min)
    if lowest < GTA6_FLOOR_Z - 0.02:
        lift = (GTA6_FLOOR_Z + 0.01) - lowest
        off0[2] += lift
        off1[2] += lift
        final_m_min += lift
        final_f_min += lift

    # Compute final residual contact error for logging
    res_dists = []
    for f0, f1 in zip(fk0, fk1):
        p0, q0 = f0["SKEL_Pelvis"]
        p1, q1 = f1["SKEL_Pelvis"]
        pb, pt = eval_penis_chain(v_add(p0, tuple(off0)), q0, best_bend)
        if mode == "vaginal":
            tgt = v_add(v_add(p1, tuple(off1)), q_rot(q1, FR1_VAGINA_IN_PELVIS))
            src = v_add(pb, v_scale(v_sub(pt, pb), 0.35))
        elif mode == "oral":
            h1, qh1 = f1["SKEL_Head"]
            tgt = v_add(v_add(h1, tuple(off1)), q_rot(qh1, FR1_MOUTH_IN_HEAD))
            src = v_add(pb, v_scale(v_sub(pt, pb), 0.50))
        elif mode == "cunnilingus":
            h0, qh0 = f0["SKEL_Head"]
            src = v_add(v_add(h0, tuple(off0)), q_rot(qh0, MR1_MOUTH_IN_HEAD))
            tgt = v_add(v_add(p1, tuple(off1)), q_rot(q1, FR1_VAGINA_IN_PELVIS))
        else:
            h0, qh0 = f0["SKEL_Head"]
            h1, qh1 = f1["SKEL_Head"]
            src = v_add(v_add(h0, tuple(off0)), q_rot(qh0, MR1_MOUTH_IN_HEAD))
            tgt = v_add(v_add(h1, tuple(off1)), q_rot(qh1, FR1_MOUTH_IN_HEAD))
        d = v_sub(src, tgt)
        res_dists.append(math.sqrt(v_dot(d, d)))
    mean_err = sum(res_dists) / len(res_dists)
    return (
        [round(v, 4) for v in off0],
        [round(v, 4) for v in off1],
        round(best_bend, 1),
        f"mode={mode:11s} bend={best_bend:+5.1f}deg minZ=({final_m_min:+.2f},{final_f_min:+.2f}) off0=({off0[0]:+.2f},{off0[1]:+.2f},{off0[2]:+.2f}) off1=({off1[0]:+.2f},{off1[1]:+.2f},{off1[2]:+.2f}) err={mean_err*100:.1f}cm",
    )


def build_pack_from_zip(
    zip_path: str,
    pack_id: str,
    pack_name: str,
    stage_specs: list,
    out_packs_dir: str,
    sky_male: dict,
    sky_female: dict,
    gta_mr1: dict,
    gta_fr1: dict,
):
    """
    stage_specs: list of dicts:
      { "id": str, "label": str, "anim_base": str, "strip": "top"|"full"|"none", "mode": "vaginal"|"oral"|"kiss"|"cunnilingus" }
    """
    pack_dir = os.path.join(out_packs_dir, pack_id)
    os.makedirs(pack_dir, exist_ok=True)

    with zipfile.ZipFile(zip_path) as z:
        # Index all .hkx files by lowercase basename
        hkx_map = {}
        for nm in z.namelist():
            if nm.lower().endswith(".hkx"):
                hkx_map[os.path.basename(nm).lower()] = nm

        stages_manifest = []
        for spec in stage_specs:
            base = spec["anim_base"]
            k0 = f"{base}_0.hkx".lower()
            k1 = f"{base}_1.hkx".lower()
            if k0 not in hkx_map or k1 not in hkx_map:
                raise FileNotFoundError(f"Missing paired HKX for {base}: {k0} / {k1}")

            # Check OStim actor gender order if reversed
            swap = spec.get("swap_actors", False)
            b_male = z.read(hkx_map[k1 if swap else k0])
            b_female = z.read(hkx_map[k0 if swap else k1])

            res_m = retarget_hkx_to_actor_clip(b_male, sky_male, gta_mr1, rig_kind=0)
            res_f = retarget_hkx_to_actor_clip(b_female, sky_female, gta_fr1, rig_kind=1)

            # Match frame count to min of both actors (OStim pairs almost always match exactly)
            fc = min(res_m["frame_count"], res_f["frame_count"])
            fps = res_m["fps"]
            for actor in (res_m["actor"], res_f["actor"]):
                for tr in actor["tracks"]:
                    if tr.get("rot"):
                        tr["rot"] = tr["rot"][:fc]
                    if tr.get("trans"):
                        tr["trans"] = tr["trans"][:fc]

            mode = spec.get("mode", "vaginal")
            gmode = spec.get("ground", "both")
            off0, off1, bend_deg, align_summary = solve_stage_alignment(
                res_m["actor"], res_f["actor"], gta_mr1, gta_fr1, fc, mode, gmode
            )

            fname = f"{spec['id']}.panim"
            out_path = os.path.join(pack_dir, fname)
            nbytes = write_panim(out_path, fps, fc, True, [res_m["actor"], res_f["actor"]])
            print(
                f"  [OK] {spec['id']:20s} ({fc:3d}f @ {fps:.0f}fps, {len(res_m['actor']['tracks'])}+{len(res_f['actor']['tracks'])}b) "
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
        "anchor_type": "bed",
        "stages": stages_manifest,
    }
    with open(os.path.join(pack_dir, "pack.json"), "w", encoding="utf-8") as f:
        json.dump(manifest, f, indent=2)
    print(f"Wrote pack '{pack_name}' -> {pack_dir} ({len(stages_manifest)} stages)")


def main():
    ap = argparse.ArgumentParser(description="Convert Skyrim OStim HKX packs directly to GTA 6 .panim packs")
    ap.add_argument("--billyy-zip", required=True, help="Path to source HKX animation pack .zip")
    ap.add_argument("--out-dir", default="packs", help="Output directory for compiled .panim packs")
    args = ap.parse_args()

    sky_male = load_skyrim_skeleton(os.path.join(RIGS_DIR, "skyrim", "skeleton.hkx"))
    sky_female = load_skyrim_skeleton(os.path.join(RIGS_DIR, "skyrim", "skeleton_female.hkx"))
    gta_mr1 = json.load(open(os.path.join(RIGS_DIR, "gta6_mr1_bind.json"), "r", encoding="utf-8"))
    gta_fr1 = json.load(open(os.path.join(RIGS_DIR, "gta6_fr1_bind.json"), "r", encoding="utf-8"))

    # Curated starter pack replacing the placeholder `mandy_bedroom_core` with real Billyy OStim
    # full-body paired scenes covering Foreplay -> Oral -> Missionary -> Doggystyle -> Cowgirl -> Spooning!
    mandy_core_stages = [
        {"id": "01_kiss_foreplay", "label": "Standing Kiss & Foreplay", "anim_base": "BillyyExt_B_B_SKiss1_2", "strip": "full", "mode": "kiss", "ground": "both"},
        {"id": "02_kneel_oral", "label": "Kneeling Oral", "anim_base": "BillyyExt_B_B_KneelBJ2_3", "strip": "full", "mode": "oral", "ground": "both"},
        {"id": "03_missionary_slow", "label": "Missionary (Slow)", "anim_base": "BillyyExt_B_B_Miss2_2", "strip": "full", "mode": "vaginal", "ground": "actor1"},
        {"id": "04_missionary_fast", "label": "Missionary (Fast)", "anim_base": "BillyyExt_B_B_Miss2_4", "strip": "full", "mode": "vaginal", "ground": "actor1"},
        {"id": "05_mating_press", "label": "Mating Press", "anim_base": "BillyyExt_B_B_MatingP_3", "strip": "full", "mode": "vaginal", "ground": "actor1"},
        {"id": "06_cowgirl", "label": "Cowgirl", "anim_base": "BillyyExt_B_B_Cowgirl1_3", "strip": "full", "mode": "vaginal", "ground": "actor0"},
        {"id": "07_reverse_cowgirl", "label": "Reverse Cowgirl", "anim_base": "BillyyExt_B_B_RCG2_3", "strip": "full", "mode": "vaginal", "ground": "actor0"},
        {"id": "08_doggystyle_slow", "label": "Doggystyle (Slow)", "anim_base": "BillyyExt_B_B_Doggy1_2", "strip": "full", "mode": "vaginal", "ground": "both"},
        {"id": "09_doggystyle_fast", "label": "Doggystyle (Fast)", "anim_base": "BillyyExt_B_B_Doggy1_4", "strip": "full", "mode": "vaginal", "ground": "both"},
        {"id": "10_spooning", "label": "Spooning Embrace", "anim_base": "BillyyExt_B_B_LayEmbrace_3", "strip": "full", "mode": "vaginal", "ground": "actor1"},
        {"id": "11_standing_face", "label": "Standing Face-to-Face", "anim_base": "BillyyExt_B_B_StandFace_3", "strip": "full", "mode": "vaginal", "ground": "actor0"},
    ]

    build_pack_from_zip(
        args.billyy_zip,
        pack_id="mandy_bedroom_core",
        pack_name="Billyy Bedroom Collection (11 Positions)",
        stage_specs=mandy_core_stages,
        out_packs_dir=args.out_dir,
        sky_male=sky_male,
        sky_female=sky_female,
        gta_mr1=gta_mr1,
        gta_fr1=gta_fr1,
    )

    extended_stages = [
        {"id": "01_lotus_sitting", "label": "Lotus (Sitting)", "anim_base": "BillyyExt_B_B_LotusSit_3", "strip": "full", "mode": "vaginal", "ground": "actor0"},
        {"id": "02_side_by_side", "label": "Side-by-Side", "anim_base": "BillyyExt_B_B_Side2_3", "strip": "full", "mode": "vaginal", "ground": "actor1"},
        {"id": "03_prone", "label": "Prone", "anim_base": "BillyyExt_B_B_LayProne_3", "strip": "full", "mode": "vaginal", "ground": "actor1"},
        {"id": "04_standing_rear", "label": "Standing From Behind", "anim_base": "BillyyExt_B_B_Stand_3", "strip": "full", "mode": "vaginal", "ground": "both"},
        {"id": "05_sixty_nine", "label": "69", "anim_base": "BillyyExt_B_B_Lay692_3", "strip": "full", "mode": "oral", "ground": "actor0"},
        {"id": "06_laying_oral", "label": "Laying Oral", "anim_base": "BillyyExt_B_B_LayingBJ2_3", "strip": "full", "mode": "oral", "ground": "actor0"},
        {"id": "07_cunnilingus", "label": "Laying Cunnilingus", "anim_base": "BillyyExt_B_B_LayCunn_3", "strip": "full", "mode": "cunnilingus", "ground": "actor1"},
        {"id": "08_amazon", "label": "Amazon", "anim_base": "BillyyExt_B_B_Amazon_3", "strip": "full", "mode": "vaginal", "ground": "actor0"},
    ]

    build_pack_from_zip(
        args.billyy_zip,
        pack_id="billyy_extended",
        pack_name="Billyy Extended Positions (8 Positions)",
        stage_specs=extended_stages,
        out_packs_dir=args.out_dir,
        sky_male=sky_male,
        sky_female=sky_female,
        gta_mr1=gta_mr1,
        gta_fr1=gta_fr1,
    )


if __name__ == "__main__":
    main()
