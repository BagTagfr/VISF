#!/usr/bin/env python3
"""
compile_pack.py — Compile paired Blender .glb animations into GTA 6 .panim binary packs
for the bbc-mods `intimacy` Runtime Skeleton Pose Driver.

Binary format (.panim, little-endian, version 1):
  Header (32 bytes):
    0x00  u8[4]   magic = b"PANM"
    0x04  u16     version = 1
    0x06  u16     flags (bit 0 = looping)
    0x08  f32     fps (e.g. 30.0)
    0x0C  u32     frame_count (>= 1)
    0x10  u16     actor_count (2)
    0x12  u16     reserved = 0
    0x14  u32     total_tracks
    0x18  f32     duration_secs
    0x1C  u32     reserved2 = 0

  For each actor (actor_count):
    ActorHeader (32 bytes):
      0x00  f32[3]  root_offset_xyz (RAGE Z-up meters relative to scene anchor)
      0x0C  f32     root_yaw_rad    (RAGE Z-up heading offset)
      0x10  u16     track_count
      0x12  u16     rig_kind        (0 = male_mr1, 1 = female_fr1)
      0x14  u32[3]  reserved = 0

    For each track (track_count):
      TrackHeader (8 bytes):
        0x00  u32   bone_hash = joaat32(bone_name.lower())
        0x04  u8    channels  (bit 0 = rotation quat, bit 1 = translation vec3)
        0x05  u8[3] pad = 0
      If channels & 1:
        frame_count * f32[4]  local rotation quaternion (x, y, z, w) in RAGE Z-up
      If channels & 2:
        frame_count * f32[3]  local translation (x, y, z) in RAGE Z-up

Coordinate conversion (exact inverse of src/Leonida/tools/anim_glb.py Z_UP_TO_Y_UP):
  glTF Y-up (x, y, z) -> RAGE Z-up (x, -z, y)
  Quaternion conjugation by Q_y2z = (+sqrt(0.5), 0, 0, +sqrt(0.5)) (+90 deg about X).
"""

import argparse
import json
import math
import os
import struct
import sys

MAGIC = b"PANM"
VERSION = 1

# Exact +90 deg about X (inverse of anim_glb.py's -90 deg Z_UP_TO_Y_UP)
S2 = math.sqrt(0.5)
Q_Y2Z = (S2, 0.0, 0.0, S2)
Q_Z2Y = (-S2, 0.0, 0.0, S2)


def joaat32(name: str) -> int:
    h = 0
    for b in name.lower().encode("ascii"):
        h = (h + b) & 0xFFFFFFFF
        h = (h + ((h << 10) & 0xFFFFFFFF)) & 0xFFFFFFFF
        h ^= h >> 6
    h = (h + ((h << 3) & 0xFFFFFFFF)) & 0xFFFFFFFF
    h ^= h >> 11
    h = (h + ((h << 15) & 0xFFFFFFFF)) & 0xFFFFFFFF
    return h


def q_mul(a, b):
    ax, ay, az, aw = a
    bx, by, bz, bw = b
    return (
        aw * bx + ax * bw + ay * bz - az * by,
        aw * by - ax * bz + ay * bw + az * bx,
        aw * bz + ax * by - ay * bx + az * bw,
        aw * bw - ax * bx - ay * by - az * bz,
    )


def q_norm(q):
    x, y, z, w = q
    n = math.sqrt(x * x + y * y + z * z + w * w)
    if n < 1e-8:
        return (0.0, 0.0, 0.0, 1.0)
    return (x / n, y / n, z / n, w / n)


def q_from_axis_angle(ax, ay, az, rad):
    s = math.sin(rad * 0.5)
    c = math.cos(rad * 0.5)
    return q_norm((ax * s, ay * s, az * s, c))


def vec_gltf_to_rage(v):
    return (v[0], -v[2], v[1])


def quat_gltf_to_rage(q):
    return q_norm(q_mul(q_mul(Q_Y2Z, q), Q_Z2Y))


def write_panim(path: str, fps: float, frame_count: int, looping: bool, actors: list):
    total_tracks = sum(len(a["tracks"]) for a in actors)
    duration = max(0.0, (frame_count - 1) / fps) if frame_count > 1 else (1.0 / fps)
    flags = 1 if looping else 0
    buf = bytearray()
    buf += struct.pack(
        "<4sHHfIHHIfI",
        MAGIC,
        VERSION,
        flags,
        float(fps),
        int(frame_count),
        len(actors),
        0,
        total_tracks,
        float(duration),
        0,
    )
    for actor in actors:
        ox, oy, oz = actor.get("root_offset", (0.0, 0.0, 0.0))
        yaw = float(actor.get("root_yaw", 0.0))
        rig_kind = int(actor.get("rig_kind", 0))
        tracks = actor["tracks"]
        buf += struct.pack(
            "<ffffHHIII",
            float(ox),
            float(oy),
            float(oz),
            yaw,
            len(tracks),
            rig_kind,
            0,
            0,
            0,
        )
        for tr in tracks:
            bhash = tr["bone_hash"] if isinstance(tr["bone_hash"], int) else joaat32(tr["bone_hash"])
            has_r = "rot" in tr and tr["rot"] is not None
            has_t = "trans" in tr and tr["trans"] is not None
            ch = (1 if has_r else 0) | (2 if has_t else 0)
            buf += struct.pack("<IB3x", bhash, ch)
            if has_r:
                assert len(tr["rot"]) == frame_count, f"rot length mismatch for {tr.get('name')}"
                for q in tr["rot"]:
                    qn = q_norm(q)
                    buf += struct.pack("<ffff", qn[0], qn[1], qn[2], qn[3])
            if has_t:
                assert len(tr["trans"]) == frame_count, f"trans length mismatch for {tr.get('name')}"
                for t in tr["trans"]:
                    buf += struct.pack("<fff", float(t[0]), float(t[1]), float(t[2]))
    os.makedirs(os.path.dirname(os.path.abspath(path)), exist_ok=True)
    with open(path, "wb") as f:
        f.write(buf)
    return len(buf)


def read_glb(path: str):
    with open(path, "rb") as f:
        data = f.read()
    magic, version, length = struct.unpack_from("<4sII", data, 0)
    if magic != b"glTF" or version != 2:
        raise ValueError(f"{path}: not a glTF 2.0 binary (.glb)")
    off = 12
    gltf_json = None
    bin_chunk = b""
    while off + 8 <= len(data):
        clen, ctype = struct.unpack_from("<II", data, off)
        off += 8
        chunk = data[off : off + clen]
        off += clen
        if ctype == 0x4E4F534A:  # JSON
            gltf_json = json.loads(chunk.decode("utf-8"))
        elif ctype == 0x004E4942:  # BIN
            bin_chunk = chunk
    if gltf_json is None:
        raise ValueError(f"{path}: missing JSON chunk")
    return gltf_json, bin_chunk


def read_accessor(gltf, bin_chunk, idx):
    acc = gltf["accessors"][idx]
    bv = gltf["bufferViews"][acc["bufferView"]]
    count = acc["count"]
    ctype = acc["componentType"]
    atype = acc["type"]
    fmt_map = {5120: "b", 5121: "B", 5122: "h", 5123: "H", 5125: "I", 5126: "f"}
    ncomp_map = {"SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4, "MAT4": 16}
    fmt = "<" + fmt_map[ctype] * ncomp_map[atype]
    elem_sz = struct.calcsize(fmt)
    stride = bv.get("byteStride", elem_sz)
    base = bv.get("byteOffset", 0) + acc.get("byteOffset", 0)
    out = []
    for i in range(count):
        vals = struct.unpack_from(fmt, bin_chunk, base + i * stride)
        out.append(vals[0] if len(vals) == 1 else vals)
    return out


def sample_linear(times, values, t, is_quat=False):
    if t <= times[0]:
        return values[0]
    if t >= times[-1]:
        return values[-1]
    lo, hi = 0, len(times) - 1
    while lo + 1 < hi:
        mid = (lo + hi) // 2
        if times[mid] <= t:
            lo = mid
        else:
            hi = mid
    dt = times[hi] - times[lo]
    alpha = (t - times[lo]) / dt if dt > 1e-8 else 0.0
    a, b = values[lo], values[hi]
    if is_quat:
        dot = a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3]
        if dot < 0.0:
            b = (-b[0], -b[1], -b[2], -b[3])
        return q_norm(tuple(a[i] + (b[i] - a[i]) * alpha for i in range(4)))
    return tuple(a[i] + (b[i] - a[i]) * alpha for i in range(3))


def compile_glb_to_panim(
    glb_path: str,
    out_panim: str,
    fps: float = 30.0,
    looping: bool = True,
    actor0_prefix: str = "Actor0_",
    actor1_prefix: str = "Actor1_",
    convert_yup: bool = True,
):
    gltf, bin_chunk = read_glb(glb_path)
    nodes = gltf.get("nodes", [])
    anims = gltf.get("animations", [])
    if not anims:
        raise ValueError(f"{glb_path}: no animations found")
    anim = anims[0]
    samplers = anim["samplers"]

    # Determine animation time span
    max_t = 0.0
    sampler_cache = {}
    for si, smp in enumerate(samplers):
        times = read_accessor(gltf, bin_chunk, smp["input"])
        vals = read_accessor(gltf, bin_chunk, smp["output"])
        sampler_cache[si] = (times, vals)
        if times:
            max_t = max(max_t, float(times[-1]))

    frame_count = max(2, int(round(max_t * fps)) + 1)
    sample_times = [i / fps for i in range(frame_count)]

    # Split channels into actor 0 (male/Jason) and actor 1 (female/Mandy) by node name prefix
    # or armature hierarchy (nodes containing "mandy" / "female" / "actor1" -> actor 1).
    parent_of = {}
    for ni, node in enumerate(nodes):
        for ch in node.get("children", []):
            parent_of[ch] = ni

    def classify_node(ni):
        cur = ni
        while cur is not None:
            nm = nodes[cur].get("name", "")
            low = nm.lower()
            if nm.startswith(actor1_prefix) or "actor1" in low or "mandy" in low or "female" in low:
                return 1
            if nm.startswith(actor0_prefix) or "actor0" in low or "jason" in low or "male" in low:
                return 0
            cur = parent_of.get(cur)
        return 0

    def clean_bone_name(raw_name: str) -> str:
        s = raw_name
        for pref in (actor0_prefix, actor1_prefix, "Actor0:", "Actor1:", "Jason_", "Mandy_"):
            if s.startswith(pref):
                s = s[len(pref) :]
        # Strip Blender .001 duplicate suffixes
        if "." in s and s.rsplit(".", 1)[1].isdigit():
            s = s.rsplit(".", 1)[0]
        return s

    actor_tracks = [{}, {}]
    for ch in anim["channels"]:
        tgt = ch["target"]
        ni = tgt.get("node")
        path = tgt.get("path")
        if ni is None or path not in ("rotation", "translation"):
            continue
        raw_name = nodes[ni].get("name", "")
        bname = clean_bone_name(raw_name)
        if not bname.upper().startswith(("SKEL_", "FB_", "PH_")):
            continue
        ai = classify_node(ni)
        times, vals = sampler_cache[ch["sampler"]]
        is_q = path == "rotation"
        sampled = [sample_linear(times, vals, t, is_quat=is_q) for t in sample_times]
        if convert_yup:
            if is_q:
                sampled = [quat_gltf_to_rage(q) for q in sampled]
            else:
                sampled = [vec_gltf_to_rage(v) for v in sampled]
        entry = actor_tracks[ai].setdefault(bname, {"name": bname, "bone_hash": joaat32(bname), "rot": None, "trans": None})
        if is_q:
            entry["rot"] = sampled
        else:
            entry["trans"] = sampled

    actors = [
        {"rig_kind": 0, "root_offset": (0.0, 0.0, 0.0), "root_yaw": 0.0, "tracks": list(actor_tracks[0].values())},
        {"rig_kind": 1, "root_offset": (0.0, 0.0, 0.0), "root_yaw": 0.0, "tracks": list(actor_tracks[1].values())},
    ]
    nbytes = write_panim(out_panim, fps, frame_count, looping, actors)
    return {
        "out": out_panim,
        "bytes": nbytes,
        "frames": frame_count,
        "fps": fps,
        "actor0_tracks": len(actors[0]["tracks"]),
        "actor1_tracks": len(actors[1]["tracks"]),
    }


def generate_sample_pack(out_dir: str):
    """
    Generate a clean procedural test pack (`mandy_bedroom_core`) with 4 selectable stages
    so the Runtime Skeleton Pose Driver, stage switching, speed scaling, alignment nudging,
    undressing, and COM_KBOS_NEIGHB trigger can be validated end-to-end immediately, before
    dropping in full Blender-retargeted animations.
    """
    pack_dir = os.path.join(out_dir, "mandy_bedroom_core")
    os.makedirs(pack_dir, exist_ok=True)
    fps = 30.0
    frames = 60  # 2.0 s seamless loop at 1.0x speed

    def make_stage_tracks(amp_pelvis, pitch_a0, pitch_a1, arm_reach, offset_a0, yaw_a0, offset_a1, yaw_a1):
        a0_pelvis_rot, a0_pelvis_pos, a0_spine, a0_head, a0_larm, a0_rarm = [], [], [], [], [], []
        a1_pelvis_rot, a1_pelvis_pos, a1_spine, a1_head, a1_larm, a1_rarm = [], [], [], [], [], []
        for f in range(frames):
            ph = 2.0 * math.pi * f / frames
            s = math.sin(ph)
            c = math.cos(ph)
            a0_pelvis_rot.append(q_from_axis_angle(1.0, 0.0, 0.0, pitch_a0 + 0.08 * s))
            a0_pelvis_pos.append((0.0, amp_pelvis * s, 0.03 * c))
            a0_spine.append(q_from_axis_angle(1.0, 0.0, 0.0, 0.12 + 0.06 * s))
            a0_head.append(q_from_axis_angle(1.0, 0.0, 0.0, -0.15 + 0.05 * c))
            a0_larm.append(q_from_axis_angle(1.0, 0.0, 0.0, arm_reach + 0.05 * s))
            a0_rarm.append(q_from_axis_angle(1.0, 0.0, 0.0, arm_reach - 0.05 * s))

            a1_pelvis_rot.append(q_from_axis_angle(1.0, 0.0, 0.0, pitch_a1 - 0.10 * s))
            a1_pelvis_pos.append((0.0, -amp_pelvis * s, 0.04 * c))
            a1_spine.append(q_from_axis_angle(1.0, 0.0, 0.0, -0.10 - 0.06 * s))
            a1_head.append(q_from_axis_angle(1.0, 0.0, 0.0, 0.18 + 0.07 * s))
            a1_larm.append(q_from_axis_angle(1.0, 0.0, 0.0, arm_reach * 0.8 + 0.06 * c))
            a1_rarm.append(q_from_axis_angle(1.0, 0.0, 0.0, arm_reach * 0.8 - 0.06 * c))

        return [
            {
                "rig_kind": 0,
                "root_offset": offset_a0,
                "root_yaw": yaw_a0,
                "tracks": [
                    {"bone_hash": "SKEL_Pelvis", "rot": a0_pelvis_rot, "trans": a0_pelvis_pos},
                    {"bone_hash": "SKEL_Spine2", "rot": a0_spine},
                    {"bone_hash": "SKEL_Head", "rot": a0_head},
                    {"bone_hash": "SKEL_L_UpperArm", "rot": a0_larm},
                    {"bone_hash": "SKEL_R_UpperArm", "rot": a0_rarm},
                ],
            },
            {
                "rig_kind": 1,
                "root_offset": offset_a1,
                "root_yaw": yaw_a1,
                "tracks": [
                    {"bone_hash": "SKEL_Pelvis", "rot": a1_pelvis_rot, "trans": a1_pelvis_pos},
                    {"bone_hash": "SKEL_Spine2", "rot": a1_spine},
                    {"bone_hash": "SKEL_Head", "rot": a1_head},
                    {"bone_hash": "SKEL_L_UpperArm", "rot": a1_larm},
                    {"bone_hash": "SKEL_R_UpperArm", "rot": a1_rarm},
                ],
            },
        ]

    stage_specs = [
        ("stage0_foreplay", "Foreplay Embrace", 0.02, 0.05, -0.05, 0.45, (0.0, -0.28, 0.0), 0.0, (0.0, 0.28, 0.0), math.pi, False),
        ("stage1_position_a", "Position A (Missionary Slot)", 0.06, 0.25, -0.20, 0.55, (0.0, -0.18, 0.0), 0.0, (0.0, 0.18, 0.0), math.pi, True),
        ("stage2_position_b", "Position B (Rear Slot)", 0.07, 0.18, 0.30, 0.40, (0.0, -0.32, 0.0), 0.0, (0.0, 0.08, 0.0), 0.0, True),
        ("stage3_position_c", "Position C (Top Slot)", 0.06, -0.22, 0.20, 0.35, (0.0, 0.0, 0.0), 0.0, (0.0, 0.05, 0.15), math.pi, True),
    ]

    stages_manifest = []
    for sid, label, amp, p0, p1, arm, o0, y0, o1, y1, full_strip in stage_specs:
        fname = f"{sid}.panim"
        actors = make_stage_tracks(amp, p0, p1, arm, o0, y0, o1, y1)
        write_panim(os.path.join(pack_dir, fname), fps, frames, True, actors)
        stages_manifest.append(
            {
                "id": sid,
                "label": label,
                "file": fname,
                "loop": True,
                "default_speed": 1.0,
                "strip": "full" if full_strip else "top",
            }
        )

    manifest = {
        "id": "mandy_bedroom_core",
        "name": "Mandy Bedroom Core (Test / Replace with Blender Packs)",
        "version": 1,
        "anchor_type": "bed",
        "stages": stages_manifest,
    }
    with open(os.path.join(pack_dir, "pack.json"), "w", encoding="utf-8") as f:
        json.dump(manifest, f, indent=2)
    print(f"Generated sample pack at {pack_dir} ({len(stages_manifest)} stages)")


def self_test():
    # Verify exact joaat32 ground truth from docs/character_skeleton.md
    assert joaat32("SKEL_ROOT") == 0x6686685C, hex(joaat32("SKEL_ROOT"))
    assert joaat32("SKEL_Pelvis") == 0x8133DE19, hex(joaat32("SKEL_Pelvis"))
    assert joaat32("SKEL_Head") == 0x34C53E77, hex(joaat32("SKEL_Head"))
    assert joaat32("SKEL_L_Hand") == 0xA49BBD43, hex(joaat32("SKEL_L_Hand"))
    assert joaat32("SKEL_R_Hand") == 0xB35ABA83, hex(joaat32("SKEL_R_Hand"))
    # Verify Y-up -> Z-up vector & quat identity
    v = vec_gltf_to_rage((1.0, 2.0, 3.0))
    assert v == (1.0, -3.0, 2.0), v
    q = quat_gltf_to_rage((0.0, 0.0, 0.0, 1.0))
    assert abs(q[3] - 1.0) < 1e-6 and sum(abs(c) for c in q[:3]) < 1e-6, q
    print("compile_pack.py self-test: ALL PASSED")


def main():
    ap = argparse.ArgumentParser(description="Compile Blender .glb paired animations to GTA 6 .panim packs")
    ap.add_argument("--glb", help="Input paired .glb animation file")
    ap.add_argument("--out", help="Output .panim file path")
    ap.add_argument("--fps", type=float, default=30.0)
    ap.add_argument("--no-loop", action="store_true")
    ap.add_argument("--no-yup", action="store_true", help="Input .glb is already RAGE Z-up")
    ap.add_argument("--generate-sample", metavar="PACKS_DIR", help="Generate sample test pack into PACKS_DIR")
    ap.add_argument("--self-test", action="store_true")
    args = ap.parse_args()

    if args.self_test:
        self_test()
        return
    if args.generate_sample:
        generate_sample_pack(args.generate_sample)
        return
    if not args.glb or not args.out:
        ap.error("Provide --glb and --out, or --generate-sample / --self-test")
    info = compile_glb_to_panim(args.glb, args.out, fps=args.fps, looping=not args.no_loop, convert_yup=not args.no_yup)
    print(json.dumps(info, indent=2))


if __name__ == "__main__":
    main()
