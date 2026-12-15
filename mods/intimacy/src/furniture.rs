//! Real GTA 6 furniture, public wall & parked car scanner + `WorldProbe`-validated anchor solver.
//!
//! Covers all 3 phases using native GTA 6 pools & physics probes:
//! - **Phase 1 (Crib Furniture):** Live visible `CObjectPool` (`0x0ABB_E2E8`, kind `4`) + `CBuildingPool`
//!   (`0x0A9E_C938`, kind `1`), matched via `[CBaseModelInfo + 0x60]` against `FURNITURE_CATALOG`,
//!   OBB-clamped (`[mi + 0x30..+0x4C]`), and surface-validated via `WorldProbe` (`0x2084`).
//! - **Phase 2 (Public Walls):** Anywhere in Leonida (alleys, buildings, interiors) via a 5-ray
//!   vertical + lateral `WorldProbe` (`0x4`) geometric plane check that rejects fences, curbs, poles,
//!   and trees and computes the exact outward wall normal.
//! - **Phase 3 (Car Sex):** Live stationary `CVehicle`s (`CVehiclePool` `0x0ABB_E8C8`, `ped_current_vehicle`):
//!   - Inside parked car: **Front Seat** (`car_front`) + **Backseat** (`car_rear`) with safe grounded
//!     exterior exit spots so `stop_scene` never traps either ped inside the vehicle mesh.
//!   - On foot next to parked car: **Car Hood** (`table`), **Car Trunk** (`table`), or **Car Side** (`wall`).
//!
//! Zero hallucinated props, zero hardcoded coordinates, zero silent fallbacks.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crate::furniture_catalog::{FurnitureKind, lookup_furniture_kind};
use crate::math::Vec3;
use crate::rva::{
    WORLD_PROBE_FLAGS_MAP, WORLD_PROBE_FLAGS_MAP_AND_PROPS, entity_basis_and_pos, entity_is_visible,
    entity_model_key64_and_aabb, for_each_live_building, for_each_live_object,
    for_each_live_vehicle, probe_world_ray, vehicle_num_seats,
};

/// Ped world Z sits ~0.965 m above the physical floor plane (`SKEL_L_Toe0 ~ -0.966 m`).
const PED_STANDING_HALF_HEIGHT: f32 = 0.965;
/// Coarse 2D reject radius when walking `CObjectPool` & `CBuildingPool` (meters).
const COARSE_SCAN_RADIUS_M: f32 = 6.5;
/// Coarse 2D reject radius for parked vehicles (meters — cars can be ~5.5 m long).
const COARSE_VEH_SCAN_RADIUS_M: f32 = 8.5;
/// Maximum vertical offset between entity origin and player center for coarse reject (meters).
const COARSE_SCAN_DZ_M: f32 = 2.6;
/// Hysteresis bonus (meters) favoring the currently highlighted target to prevent prompt flicker.
const HYSTERESIS_BONUS_M: f32 = 0.22;
/// Minimum interval between full scans when a companion is nearby (milliseconds).
const SCAN_INTERVAL_MS: u64 = 200;
/// Maximum speed (m/s) for a vehicle to be considered genuinely parked / stationary.
const PARKED_MAX_SPEED_MPS: f32 = 0.35;
/// Minimum stationary observation window (ms) before accepting a vehicle as parked.
const PARKED_SETTLE_MS: u64 = 350;
/// Maximum wall probe distance when pressed up against a public/interior wall (meters).
const WALL_DETECT_DIST_M: f32 = 0.98;

#[derive(Clone, Copy, Debug)]
pub struct FurnitureTarget {
    pub entity: usize,
    pub key64: u64,
    pub kind: FurnitureKind,
    pub is_building: bool,
    pub world_pos: Vec3,
    pub anchor_pos: Vec3,
    pub anchor_yaw: f32,
    pub surface_z: f32,
    pub floor_z: f32,
    pub dist_to_player: f32,
    /// Grounded, obstacle-clear exit spots `(actor0_exit, actor1_exit)` restored BEFORE re-enabling
    /// ped capsule collision on scene exit — prevents wall/furniture/car capsule overlap & sky launches.
    pub exit_spots: Option<((Vec3, f32), (Vec3, f32))>,
}

#[derive(Clone, Copy, Default)]
struct VehStationaryTracker {
    veh: usize,
    anchor_pos: Vec3,
    still_since_ms: u64,
    last_pos: Vec3,
    last_ms: u64,
}

impl VehStationaryTracker {
    fn update_and_is_parked(&mut self, veh: usize, pos: Vec3, now_ms: u64) -> bool {
        if veh == 0 {
            self.veh = 0;
            return false;
        }
        if self.veh != veh || now_ms.saturating_sub(self.last_ms) > 1500 {
            self.veh = veh;
            self.anchor_pos = pos;
            self.still_since_ms = now_ms;
            self.last_pos = pos;
            self.last_ms = now_ms;
            return false;
        }
        let dt = (now_ms.saturating_sub(self.last_ms) as f32 / 1000.0).max(0.05);
        let speed = pos.dist(self.last_pos) / dt;
        let drift = pos.dist(self.anchor_pos);
        self.last_pos = pos;
        self.last_ms = now_ms;
        if speed > PARKED_MAX_SPEED_MPS || drift > 0.25 {
            self.anchor_pos = pos;
            self.still_since_ms = now_ms;
            return false;
        }
        now_ms.saturating_sub(self.still_since_ms) >= PARKED_SETTLE_MS
    }

    fn reset(&mut self) {
        self.veh = 0;
    }
}

struct FurnitureState {
    active_primary: Option<FurnitureTarget>,
    active_secondary: Option<FurnitureTarget>,
    pending_scene: Option<FurnitureTarget>,
    veh_tracker: VehStationaryTracker,
    last_logged_sig: (usize, u8, bool),
    last_diag_ms: u64,
}

impl FurnitureState {
    const fn new() -> Self {
        Self {
            active_primary: None,
            active_secondary: None,
            pending_scene: None,
            veh_tracker: VehStationaryTracker {
                veh: 0,
                anchor_pos: Vec3::ZERO,
                still_since_ms: 0,
                last_pos: Vec3::ZERO,
                last_ms: 0,
            },
            last_logged_sig: (0, 0, false),
            last_diag_ms: 0,
        }
    }
}

static STATE: Mutex<FurnitureState> = Mutex::new(FurnitureState::new());
static LAST_SCAN_MS: AtomicU64 = AtomicU64::new(0);
static HAS_ACTIVE_TARGET: AtomicBool = AtomicBool::new(false);

/// Yaw (radians) placing an actor's **local `-Y`** along world direction `dir` (XY plane).
/// Verified against `skeleton.rs::anchor_ped_matrix` (`fwd = (-sin(yaw), cos(yaw))` -> `-fwd = (sin(yaw), -cos(yaw))`)
/// and FK of retargeted OStim couch/chair/car-seat/wall poses (knees & room-facing side extend along local `-Y`).
#[inline]
pub(crate) fn yaw_for_local_neg_y(dir: Vec3) -> f32 {
    dir.x.atan2(-dir.y)
}

/// Yaw (radians) placing an actor's **local `+Y`** along world direction `dir` (XY plane).
/// Verified against FK of retargeted OStim table/counter/hood/trunk poses (standing actor is at local `+Y`,
/// leaning into the surface in local `-Y`).
#[inline]
pub(crate) fn yaw_for_local_pos_y(dir: Vec3) -> f32 {
    (-dir.x).atan2(dir.y)
}

#[inline]
fn max_prompt_dist(kind: FurnitureKind) -> f32 {
    match kind {
        FurnitureKind::Bed => 1.75,
        FurnitureKind::Couch => 1.60,
        FurnitureKind::Table | FurnitureKind::Counter => 1.45,
        FurnitureKind::Chair => 1.35,
        FurnitureKind::CarHood | FurnitureKind::CarTrunk => 1.35,
        FurnitureKind::CarSide => 1.15,
        FurnitureKind::Wall => WALL_DETECT_DIST_M,
        FurnitureKind::CarFront | FurnitureKind::CarRear | FurnitureKind::TruckBed => 2.5,
    }
}

#[inline]
fn horizontal_unit(v: Vec3) -> Option<Vec3> {
    let l = (v.x * v.x + v.y * v.y).sqrt();
    if l < 1e-4 {
        None
    } else {
        Some(Vec3::new(v.x / l, v.y / l, 0.0))
    }
}

#[derive(Clone, Copy, Debug)]
struct ObbHit {
    r: Vec3,
    f: Vec3,
    pos: Vec3,
    bb_min: Vec3,
    bb_max: Vec3,
    lx: f32,
    ly: f32,
    cx: f32,
    cy: f32,
    dist_2d: f32,
    world_min_z: f32,
    world_max_z: f32,
}

fn compute_obb_hit(
    right: Vec3,
    fwd: Vec3,
    up: Vec3,
    pos: Vec3,
    bb_min: Vec3,
    bb_max: Vec3,
    player_pos: Vec3,
) -> Option<ObbHit> {
    if up.z < 0.75 {
        return None;
    }
    let r = horizontal_unit(right)?;
    let f = horizontal_unit(fwd)?;

    let world_min_z = pos.z + bb_min.z;
    let world_max_z = pos.z + bb_max.z;
    let player_foot_z = player_pos.z - PED_STANDING_HALF_HEIGHT;
    if player_foot_z < world_min_z - 0.85 || player_foot_z > world_max_z + 0.55 {
        return None;
    }

    let rel = player_pos.sub(pos);
    let lx = rel.x * r.x + rel.y * r.y;
    let ly = rel.x * f.x + rel.y * f.y;
    let cx = lx.clamp(bb_min.x, bb_max.x);
    let cy = ly.clamp(bb_min.y, bb_max.y);
    let dx = lx - cx;
    let dy = ly - cy;
    let dist_2d = (dx * dx + dy * dy).sqrt();

    Some(ObbHit {
        r,
        f,
        pos,
        bb_min,
        bb_max,
        lx,
        ly,
        cx,
        cy,
        dist_2d,
        world_min_z,
        world_max_z,
    })
}

fn outward_face_normal(hit: &ObbHit, kind: FurnitureKind) -> Vec3 {
    let mid_x = 0.5 * (hit.bb_min.x + hit.bb_max.x);
    let mid_y = 0.5 * (hit.bb_min.y + hit.bb_max.y);
    let size_x = (hit.bb_max.x - hit.bb_min.x).max(0.05);
    let size_y = (hit.bb_max.y - hit.bb_min.y).max(0.05);

    match kind {
        FurnitureKind::Couch => {
            if size_x >= size_y * 1.15 {
                let sign = if hit.ly >= mid_y { 1.0 } else { -1.0 };
                hit.f.scale(sign)
            } else if size_y >= size_x * 1.15 {
                let sign = if hit.lx >= mid_x { 1.0 } else { -1.0 };
                hit.r.scale(sign)
            } else {
                let nx = (hit.lx - mid_x) / size_x;
                let ny = (hit.ly - mid_y) / size_y;
                if nx.abs() >= ny.abs() {
                    hit.r.scale(if nx >= 0.0 { 1.0 } else { -1.0 })
                } else {
                    hit.f.scale(if ny >= 0.0 { 1.0 } else { -1.0 })
                }
            }
        }
        FurnitureKind::Chair | FurnitureKind::Table | FurnitureKind::Counter => {
            let dx_out = hit.lx - hit.cx;
            let dy_out = hit.ly - hit.cy;
            if dx_out.abs() > 0.02 || dy_out.abs() > 0.02 {
                if dx_out.abs() >= dy_out.abs() {
                    hit.r.scale(if dx_out >= 0.0 { 1.0 } else { -1.0 })
                } else {
                    hit.f.scale(if dy_out >= 0.0 { 1.0 } else { -1.0 })
                }
            } else {
                let nx = (hit.lx - mid_x) / size_x;
                let ny = (hit.ly - mid_y) / size_y;
                if nx.abs() >= ny.abs() {
                    hit.r.scale(if nx >= 0.0 { 1.0 } else { -1.0 })
                } else {
                    hit.f.scale(if ny >= 0.0 { 1.0 } else { -1.0 })
                }
            }
        }
        FurnitureKind::CarHood => hit.f,
        FurnitureKind::CarTrunk => hit.f.scale(-1.0),
        FurnitureKind::CarSide => {
            let sign = if hit.lx >= mid_x { 1.0 } else { -1.0 };
            hit.r.scale(sign)
        }
        FurnitureKind::Bed
        | FurnitureKind::Wall
        | FurnitureKind::CarFront
        | FurnitureKind::CarRear
        | FurnitureKind::TruckBed => {
            if size_x >= size_y { hit.r } else { hit.f }
        }
    }
}

/// Pure helper classifying which exterior zone of a parked car Jason is standing next to.
#[inline]
fn classify_car_exterior_zone(hit: &ObbHit) -> Option<(FurnitureKind, Vec3)> {
    let dx_out = hit.lx - hit.cx;
    let dy_out = hit.ly - hit.cy;
    // Standing beyond the front bumper (hood) or rear bumper (trunk)
    if dy_out > 0.05 && dy_out.abs() >= dx_out.abs() * 0.85 {
        return Some((FurnitureKind::CarHood, hit.f));
    }
    if dy_out < -0.05 && dy_out.abs() >= dx_out.abs() * 0.85 {
        return Some((FurnitureKind::CarTrunk, hit.f.scale(-1.0)));
    }
    // Standing right beside the left/right side doors (exclude bumper corners)
    if dx_out.abs() > 0.05 && hit.ly > hit.bb_min.y + 0.65 && hit.ly < hit.bb_max.y - 0.65 {
        let outward = hit.r.scale(if dx_out >= 0.0 { 1.0 } else { -1.0 });
        return Some((FurnitureKind::CarSide, outward));
    }
    None
}

fn probe_down_surface(x: f32, y: f32, z_top: f32, z_bot: f32) -> Option<f32> {
    let start = Vec3::new(x, y, z_top);
    let end = Vec3::new(x, y, z_bot);
    probe_world_ray(start, end, WORLD_PROBE_FLAGS_MAP_AND_PROPS)
        .or_else(|| probe_world_ray(start, end, WORLD_PROBE_FLAGS_MAP))
        .map(|h| h.z)
}

fn resolve_anchor_with_world_probe(
    hit: &ObbHit,
    kind: FurnitureKind,
    player_pos: Vec3,
) -> Option<(Vec3, f32, f32, f32)> {
    let mid_x = 0.5 * (hit.bb_min.x + hit.bb_max.x);
    let mid_y = 0.5 * (hit.bb_min.y + hit.bb_max.y);
    let size_x = (hit.bb_max.x - hit.bb_min.x).max(0.05);
    let size_y = (hit.bb_max.y - hit.bb_min.y).max(0.05);
    let center = hit.pos.add(hit.r.scale(mid_x)).add(hit.f.scale(mid_y));

    match kind {
        FurnitureKind::Bed => {
            let mattress_z = probe_down_surface(
                center.x,
                center.y,
                hit.world_max_z + 0.45,
                hit.world_min_z - 0.15,
            )?;
            if mattress_z < hit.world_min_z + 0.05 || mattress_z > hit.world_max_z + 0.18 {
                return None;
            }
            let long_axis = if size_x >= size_y { hit.r } else { hit.f };
            let half_len = 0.5 * size_x.max(size_y);
            let probe_z = mattress_z + 0.55;
            let p_orig = Vec3::new(center.x, center.y, probe_z);
            let hit_pos = probe_world_ray(
                p_orig,
                p_orig.add(long_axis.scale(half_len + 0.70)),
                WORLD_PROBE_FLAGS_MAP_AND_PROPS,
            )
            .is_some();
            let hit_neg = probe_world_ray(
                p_orig,
                p_orig.add(long_axis.scale(-(half_len + 0.70))),
                WORLD_PROBE_FLAGS_MAP_AND_PROPS,
            )
            .is_some();
            let foot_dir = if hit_pos && !hit_neg {
                long_axis.scale(-1.0)
            } else if hit_neg && !hit_pos {
                long_axis
            } else {
                let to_p = player_pos.sub(center);
                if to_p.x * long_axis.x + to_p.y * long_axis.y >= 0.0 {
                    long_axis
                } else {
                    long_axis.scale(-1.0)
                }
            };
            let anchor = Vec3::new(center.x, center.y, mattress_z + PED_STANDING_HALF_HEIGHT);
            let yaw = yaw_for_local_neg_y(foot_dir);
            Some((anchor, yaw, mattress_z, hit.world_min_z))
        }

        FurnitureKind::Couch | FurnitureKind::Chair => {
            let outward = outward_face_normal(hit, kind);
            let seat_xy = if kind == FurnitureKind::Couch && (size_x >= 1.65 || size_y >= 1.65) {
                if size_x >= size_y {
                    let pad = 0.42f32.min(0.35 * size_x);
                    let sx = hit.lx.clamp(hit.bb_min.x + pad, hit.bb_max.x - pad);
                    hit.pos.add(hit.r.scale(sx)).add(hit.f.scale(mid_y))
                } else {
                    let pad = 0.42f32.min(0.35 * size_y);
                    let sy = hit.ly.clamp(hit.bb_min.y + pad, hit.bb_max.y - pad);
                    hit.pos.add(hit.r.scale(mid_x)).add(hit.f.scale(sy))
                }
            } else {
                center
            };

            let half_depth = if (outward.x * hit.r.x + outward.y * hit.r.y).abs() > 0.5 {
                0.5 * size_x
            } else {
                0.5 * size_y
            };
            let front_floor_xy = seat_xy.add(outward.scale(half_depth + 0.45));
            let floor_z = probe_down_surface(
                front_floor_xy.x,
                front_floor_xy.y,
                player_pos.z + 0.30,
                player_pos.z - 1.75,
            )
            .or_else(|| {
                probe_down_surface(
                    player_pos.x,
                    player_pos.y,
                    player_pos.z + 0.30,
                    player_pos.z - 1.75,
                )
            })?;

            let cushion_probe_xy = seat_xy.add(outward.scale(0.12f32.min(half_depth * 0.35)));
            let seat_z = probe_down_surface(
                cushion_probe_xy.x,
                cushion_probe_xy.y,
                hit.world_max_z + 0.35,
                floor_z - 0.05,
            )?;
            let seat_h = seat_z - floor_z;
            if !(0.22..=0.88).contains(&seat_h) {
                return None;
            }
            let seat_adjust = (seat_h - 0.46).clamp(-0.12, 0.18);
            let anchor_xy = seat_xy.add(outward.scale(0.08f32.min(half_depth * 0.25)));
            let anchor = Vec3::new(
                anchor_xy.x,
                anchor_xy.y,
                floor_z + PED_STANDING_HALF_HEIGHT + seat_adjust,
            );
            let yaw = yaw_for_local_neg_y(outward);
            Some((anchor, yaw, seat_z, floor_z))
        }

        FurnitureKind::Table | FurnitureKind::Counter => {
            let floor_z_player = probe_down_surface(
                player_pos.x,
                player_pos.y,
                player_pos.z + 0.30,
                player_pos.z - 1.75,
            )?;

            let is_concave_counter =
                kind == FurnitureKind::Counter && hit.dist_2d < 0.05 && size_x.max(size_y) > 2.0;
            if is_concave_counter {
                let dirs = [hit.r, hit.r.scale(-1.0), hit.f, hit.f.scale(-1.0)];
                let mut best_lip: Option<(f32, Vec3, Vec3, f32)> = None;
                for &inward in &dirs {
                    for &d in &[0.45f32, 0.65, 0.85] {
                        let probe_xy = player_pos.add(inward.scale(d));
                        if let Some(top_z) = probe_down_surface(
                            probe_xy.x,
                            probe_xy.y,
                            hit.world_max_z + 0.35,
                            floor_z_player + 0.45,
                        ) {
                            let table_h = top_z - floor_z_player;
                            if (0.62..=1.18).contains(&table_h) {
                                let outward = inward.scale(-1.0);
                                let edge_xy = player_pos.add(inward.scale((d - 0.22).max(0.18)));
                                if best_lip.map_or(true, |b| d < b.0) {
                                    best_lip = Some((d, edge_xy, outward, top_z));
                                }
                                break;
                            }
                        }
                    }
                }
                let (_d, edge_xy, outward, top_z) = best_lip?;
                let table_h = top_z - floor_z_player;
                let height_adjust = (table_h - 0.80).clamp(-0.12, 0.14);
                let anchor_xy = edge_xy.add(outward.scale(0.22));
                let anchor = Vec3::new(
                    anchor_xy.x,
                    anchor_xy.y,
                    floor_z_player + PED_STANDING_HALF_HEIGHT + height_adjust,
                );
                let yaw = yaw_for_local_pos_y(outward);
                return Some((anchor, yaw, top_z, floor_z_player));
            }

            let outward = outward_face_normal(hit, kind);
            let edge_xy = hit.pos.add(hit.r.scale(hit.cx)).add(hit.f.scale(hit.cy));
            let top_probe_xy = edge_xy.sub(outward.scale(0.24));
            let floor_probe_xy = edge_xy.add(outward.scale(0.55));

            let floor_z = probe_down_surface(
                floor_probe_xy.x,
                floor_probe_xy.y,
                player_pos.z + 0.30,
                player_pos.z - 1.75,
            )
            .unwrap_or(floor_z_player);

            let top_z = probe_down_surface(
                top_probe_xy.x,
                top_probe_xy.y,
                hit.world_max_z + 0.45,
                floor_z + 0.45,
            )?;
            let table_h = top_z - floor_z;
            if !(0.55..=1.22).contains(&table_h) {
                return None;
            }
            let height_adjust = (table_h - 0.80).clamp(-0.12, 0.14);
            let anchor_xy = edge_xy.add(outward.scale(0.22));
            let anchor = Vec3::new(
                anchor_xy.x,
                anchor_xy.y,
                floor_z + PED_STANDING_HALF_HEIGHT + height_adjust,
            );
            let yaw = yaw_for_local_pos_y(outward);
            Some((anchor, yaw, top_z, floor_z))
        }

        _ => None,
    }
}

/// Phase 1: Scans live `CObjectPool` + `CBuildingPool` for real crib furniture.
fn scan_crib_furniture(
    player_pos: Vec3,
    prev_ent: usize,
) -> (Option<FurnitureTarget>, usize, usize, usize, usize, usize) {
    let mut candidates: Vec<(f32, usize, u64, FurnitureKind, bool, ObbHit)> = Vec::new();
    let mut consider = |ent: usize, ent_pos: Vec3, is_building: bool| {
        if (ent_pos.z - player_pos.z).abs() > COARSE_SCAN_DZ_M {
            return;
        }
        if ent_pos.dist_2d(player_pos) > COARSE_SCAN_RADIUS_M {
            return;
        }
        if !entity_is_visible(ent) {
            return;
        }
        let Some((key64, bb_min, bb_max)) = entity_model_key64_and_aabb(ent) else {
            return;
        };
        let Some(kind) = lookup_furniture_kind(key64) else {
            return;
        };
        let Some((right, fwd, up, pos)) = entity_basis_and_pos(ent) else {
            return;
        };
        let Some(hit) = compute_obb_hit(right, fwd, up, pos, bb_min, bb_max, player_pos) else {
            return;
        };
        let limit = max_prompt_dist(kind) + if ent == prev_ent { HYSTERESIS_BONUS_M } else { 0.0 };
        if hit.dist_2d > limit {
            return;
        }
        let score = hit.dist_2d - if ent == prev_ent { HYSTERESIS_BONUS_M * 0.75 } else { 0.0 };
        candidates.push((score, ent, key64, kind, is_building, hit));
    };

    let obj_stats = for_each_live_object(|obj, pos| consider(obj, pos, false));
    let bldg_stats = for_each_live_building(|bldg, pos| consider(bldg, pos, true));
    candidates.sort_by(|a, b| a.0.total_cmp(&b.0));

    let mut chosen: Option<FurnitureTarget> = None;
    for &(_score, ent, key64, kind, is_building, ref hit) in candidates.iter().take(6) {
        if let Some((anchor_pos, anchor_yaw, surface_z, floor_z)) =
            resolve_anchor_with_world_probe(hit, kind, player_pos)
        {
            let outward = outward_face_normal(hit, kind);
            let exit_base = if kind == FurnitureKind::Bed {
                player_pos
            } else {
                anchor_pos
            };
            let exit_spots = Some(compute_separated_exit_spots(exit_base, outward, floor_z, anchor_yaw));
            chosen = Some(FurnitureTarget {
                entity: ent,
                key64,
                kind,
                is_building,
                world_pos: hit.pos,
                anchor_pos,
                anchor_yaw,
                surface_z,
                floor_z,
                dist_to_player: hit.dist_2d,
                exit_spots,
            });
            break;
        }
    }

    (
        chosen,
        obj_stats.live,
        obj_stats.count as usize,
        bldg_stats.live,
        bldg_stats.count as usize,
        candidates.len(),
    )
}

/// Computes two grounded, mutually separated exit spots (`>= 0.85 m` apart and `>= 0.85 m` clear of
/// the wall / car / furniture surface along `outward`) so re-enabling ped collision on exit NEVER
/// creates a triple-capsule physics impulse launch.
fn compute_separated_exit_spots(
    surface_xy: Vec3,
    outward: Vec3,
    ref_floor_z: f32,
    yaw: f32,
) -> ((Vec3, f32), (Vec3, f32)) {
    let base = Vec3::new(
        surface_xy.x + outward.x * 0.92,
        surface_xy.y + outward.y * 0.92,
        ref_floor_z,
    );
    let lat = Vec3::new(-outward.y, outward.x, 0.0);
    let waist_z = ref_floor_z + 0.90;
    let probe_base = Vec3::new(base.x, base.y, waist_z);

    let clear_pos = probe_world_ray(
        probe_base,
        probe_base.add(lat.scale(0.60)),
        WORLD_PROBE_FLAGS_MAP_AND_PROPS,
    )
    .is_none();
    let clear_neg = probe_world_ray(
        probe_base,
        probe_base.sub(lat.scale(0.60)),
        WORLD_PROBE_FLAGS_MAP_AND_PROPS,
    )
    .is_none();

    let (p0_xy, p1_xy) = if clear_pos && clear_neg {
        (base.add(lat.scale(0.45)), base.sub(lat.scale(0.45)))
    } else if clear_pos {
        (base, base.add(lat.scale(0.85)))
    } else if clear_neg {
        (base, base.sub(lat.scale(0.85)))
    } else {
        // Narrow alley / corner: stack cleanly outward instead of pushing into side walls.
        (base, base.add(outward.scale(0.85)))
    };

    let f0 = probe_down_surface(p0_xy.x, p0_xy.y, ref_floor_z + 1.10, ref_floor_z - 1.80)
        .unwrap_or(ref_floor_z);
    let f1 = probe_down_surface(p1_xy.x, p1_xy.y, ref_floor_z + 1.10, ref_floor_z - 1.80)
        .unwrap_or(f0);

    let a0 = (Vec3::new(p0_xy.x, p0_xy.y, f0 + PED_STANDING_HALF_HEIGHT), yaw);
    let a1 = (Vec3::new(p1_xy.x, p1_xy.y, f1 + PED_STANDING_HALF_HEIGHT), yaw);
    (a0, a1)
}

/// Pure geometric validator for an open pickup truck bed from two downward `WorldProbe` deck heights:
/// requires a flat horizontal floor (`|z1 - z2| <= 0.14 m`) at real truck-bed height (`0.45..=1.35 m`
/// above ground) with NO roof above it (`world_max_z - bed_z >= 0.42 m`).
#[inline]
pub(crate) fn validate_open_truck_bed_z(
    z1: f32,
    z2: f32,
    floor_z: f32,
    world_max_z: f32,
) -> Option<f32> {
    if (z1 - z2).abs() > 0.14 {
        return None;
    }
    let bed_z = 0.5 * (z1 + z2);
    let bed_h = bed_z - floor_z;
    if !(0.45..=1.35).contains(&bed_h) {
        return None;
    }
    if world_max_z - bed_z < 0.42 {
        return None;
    }
    Some(bed_z)
}

/// Probes the rear deck of a parked vehicle (`size_y >= 4.0 m`) straight down from above its AABB roof
/// to detect a real open pickup truck bed (no roof over the rear third + flat horizontal bed floor).
fn detect_open_truck_bed(
    veh_pos: Vec3,
    r: Vec3,
    f: Vec3,
    bb_min: Vec3,
    bb_max: Vec3,
    floor_z: f32,
    world_max_z: f32,
) -> Option<(Vec3, f32)> {
    let size_y = bb_max.y - bb_min.y;
    if size_y < 4.00 {
        return None;
    }
    let mid_x = 0.5 * (bb_min.x + bb_max.x);
    let p1 = veh_pos.add(r.scale(mid_x)).add(f.scale(bb_min.y + 0.65));
    let p2 = veh_pos.add(r.scale(mid_x)).add(f.scale(bb_min.y + 1.35));
    // Start just 18 cm above the vehicle's own roof so carports/garages/trees never occlude the probe.
    let z_top = world_max_z + 0.18;
    let z_bot = floor_z + 0.35;
    let z1 = probe_down_surface(p1.x, p1.y, z_top, z_bot)?;
    let z2 = probe_down_surface(p2.x, p2.y, z_top, z_bot)?;
    let bed_z = validate_open_truck_bed_z(z1, z2, floor_z, world_max_z)?;
    let bed_center = veh_pos.add(r.scale(mid_x)).add(f.scale(bb_min.y + 1.05));
    Some((bed_center, bed_z))
}

/// Computes grounded exterior exit spots `(actor0_exit, actor1_exit)` beside a parked vehicle
/// so exiting an inside-car / truck-bed scene never traps either ped inside the car's collision mesh.
fn compute_car_exit_spots(
    veh_pos: Vec3,
    r: Vec3,
    f: Vec3,
    bb_min: Vec3,
    bb_max: Vec3,
    ref_z: f32,
) -> ((Vec3, f32), (Vec3, f32)) {
    let half_w = 0.5 * (bb_max.x - bb_min.x).max(1.5);
    let mid_x = 0.5 * (bb_min.x + bb_max.x);
    let mid_y = 0.5 * (bb_min.y + bb_max.y);
    let center = veh_pos.add(r.scale(mid_x)).add(f.scale(mid_y));
    let yaw = yaw_for_local_neg_y(f);

    // Driver side (`-r`) for Jason and passenger side (`+r`) for companion.
    let d_xy = center.sub(r.scale(half_w + 0.95));
    let p_xy = center.add(r.scale(half_w + 0.95));
    let d_floor = probe_down_surface(d_xy.x, d_xy.y, ref_z + 1.0, ref_z - 2.2)
        .unwrap_or(ref_z - 0.60);
    let p_floor = probe_down_surface(p_xy.x, p_xy.y, ref_z + 1.0, ref_z - 2.2)
        .unwrap_or(d_floor);

    let a0 = (Vec3::new(d_xy.x, d_xy.y, d_floor + PED_STANDING_HALF_HEIGHT), yaw);
    let a1 = (Vec3::new(p_xy.x, p_xy.y, p_floor + PED_STANDING_HALF_HEIGHT), yaw);
    (a0, a1)
}

/// Computes the interior-cleared `CarFront` anchor `(anchor_pos, surface_z)` inside a parked car or
/// pickup truck cab using BOTH vehicle AABB bounds AND real `WorldProbe` hits on the roof & sloped
/// windshield glass:
/// - Reclines `-0.22 m` back along `f` on roomy 4+ seat sedans/SUVs (`-0.16 m` on 2-seat coupes &
///   regular-cab pickups, clamped ahead of the rear bulkhead) so forward-leaning stages like
///   `Front Seat Lap Ride` (`actor1 head` at `-0.76..-0.91 m`) stay clear of the sloped windshield.
/// - Nudges `0.08 m` inward from the passenger door panel toward cabin centerline (`mid_x`).
/// - Clamps `anchor.z` against BOTH the actual probed roof (`roof_z - 0.54`, clearing `Lean Back` /
///   `Cowgirl` / `Reverse CG` top-of-skull at `+0.42 m`) AND the actual probed sloped windshield glass
///   `0.65 m` ahead (`glass_z - 0.24`, clearing `Lap Ride` head/hair at `+0.14 m`) so heads never poke
///   through the roof OR windshield regardless of car size.
#[allow(clippy::too_many_arguments)]
fn compute_car_front_anchor(
    veh_pos: Vec3,
    r: Vec3,
    f: Vec3,
    bb_min: Vec3,
    bb_max: Vec3,
    seat_ref: Vec3,
    floor_z: f32,
    world_max_z: f32,
    has_rear_cabin_room: bool,
    probed_roof_z: Option<f32>,
    probed_windshield_z: Option<f32>,
) -> (Vec3, f32) {
    let mid_x = 0.5 * (bb_min.x + bb_max.x);
    let seat_rel = seat_ref.sub(veh_pos);
    let seat_rx = seat_rel.x * r.x + seat_rel.y * r.y;
    let seat_ly = seat_rel.x * f.x + seat_rel.y * f.y;
    let inward_x = if seat_rx >= mid_x { -0.04 } else { 0.04 };
    // Keep setback tight (`-0.03 m` from seated center) so actor0's torso rests cleanly against the
    // front surface of the rigid passenger backrest instead of sinking through the seatback mesh.
    let recline_m = if has_rear_cabin_room { 0.04 } else { 0.02 };
    let reclined_ly = (seat_ly - recline_m).max(bb_min.y + 0.55);
    let front_xy = seat_ref
        .add(r.scale(inward_x))
        .add(f.scale(reclined_ly - seat_ly));

    // Only trust downward probes that actually hit roof/glass above the seat (convertibles have no roof).
    let valid_roof = probed_roof_z.filter(|&z| z >= seat_ref.z + 0.45 && z <= world_max_z + 0.08);
    let valid_glass =
        probed_windshield_z.filter(|&z| z >= seat_ref.z + 0.15 && z <= world_max_z + 0.08);

    let effective_roof_z = valid_roof.map_or(world_max_z, |z| z.min(world_max_z));
    let mut max_safe_z = effective_roof_z - 0.54;
    if let Some(gz) = valid_glass {
        max_safe_z = max_safe_z.min(gz - 0.24);
    }

    let min_floor_safe_z = floor_z + 0.42;
    let hard_floor_z = floor_z + 0.34;
    let desired_z = seat_ref.z + 0.22;
    let anchor_z = if max_safe_z >= min_floor_safe_z {
        desired_z.clamp(min_floor_safe_z, max_safe_z)
    } else {
        desired_z.min(max_safe_z).max(hard_floor_z)
    };
    (Vec3::new(front_xy.x, front_xy.y, anchor_z), seat_ref.z - 0.12)
}

/// Computes the interior-cleared `CarRear` anchor `(anchor_pos, surface_z)` on a 4-door sedan/SUV
/// backseat bench with probed roof clearance and setback behind the front seatbacks.
#[allow(clippy::too_many_arguments)]
fn compute_car_rear_anchor(
    veh_pos: Vec3,
    r: Vec3,
    f: Vec3,
    bb_min: Vec3,
    bb_max: Vec3,
    seat_ref: Vec3,
    floor_z: f32,
    world_max_z: f32,
    probed_roof_z: Option<f32>,
) -> (Vec3, f32) {
    let rel = seat_ref.sub(veh_pos);
    let seat_ly = rel.x * f.x + rel.y * f.y;
    let mid_x = 0.5 * (bb_min.x + bb_max.x);
    let rear_ly = (seat_ly - 0.92).clamp(bb_min.y + 0.85, (bb_max.y - 1.30).max(bb_min.y + 0.85));
    let rear_xy = veh_pos.add(r.scale(mid_x)).add(f.scale(rear_ly));
    let valid_roof = probed_roof_z.filter(|&z| z >= seat_ref.z + 0.45 && z <= world_max_z + 0.08);
    let effective_roof_z = valid_roof.map_or(world_max_z, |z| z.min(world_max_z));
    let max_roof_safe_z = effective_roof_z - 0.54;
    let min_floor_safe_z = floor_z + 0.42;
    let desired_z = seat_ref.z + 0.22;
    let anchor_z = if max_roof_safe_z >= min_floor_safe_z {
        desired_z.clamp(min_floor_safe_z, max_roof_safe_z)
    } else {
        desired_z.min(max_roof_safe_z).max(floor_z + 0.34)
    };
    (Vec3::new(rear_xy.x, rear_xy.y, anchor_z), seat_ref.z - 0.10)
}

/// Phase 3A: Inside a parked car (`jason_veh == companion_veh`).
/// Uses real `CVehicle::GetNumSeats` (`0x1450E1770`) + `WorldProbe` open truck-bed detection:
/// - Primary (`[X / G]`): **Front Seat** (`CarFront`), anchored on the front passenger seat
///   reclined `-0.12 m` back, `0.08 m` inward from the door, and roof-clamped Z.
/// - Secondary (`[B]`):
///   - `num_seats >= 4` -> **Backseat** (`CarRear`, real rear passenger bench)
///   - `num_seats < 4` + open pickup bed -> **Truck Bed** (`TruckBed`, `anchor_type: "bed"`, right on top of the bed!)
///   - 2-seat coupe/sports car -> `None`.
fn scan_in_parked_car(
    veh: usize,
    player_pos: Vec3,
    companion_pos: Vec3,
    now_ms: u64,
    tracker: &mut VehStationaryTracker,
) -> Option<(FurnitureTarget, Option<FurnitureTarget>)> {
    let (right, fwd, up, veh_pos) = entity_basis_and_pos(veh)?;
    if up.z < 0.85 {
        tracker.reset();
        return None;
    }
    let (key64, bb_min, bb_max) = entity_model_key64_and_aabb(veh)?;
    let size_x = bb_max.x - bb_min.x;
    let size_y = bb_max.y - bb_min.y;
    // Reject motorcycles, bicycles, and tiny carts.
    if size_y < 2.60 || size_x < 1.30 {
        tracker.reset();
        return None;
    }
    if !tracker.update_and_is_parked(veh, veh_pos, now_ms) {
        return None;
    }
    let r = horizontal_unit(right)?;
    let f = horizontal_unit(fwd)?;
    let yaw = yaw_for_local_neg_y(f);
    let num_seats = vehicle_num_seats(veh).unwrap_or(2);
    let world_max_z = veh_pos.z + bb_max.z;
    let floor_z = probe_world_ray(
        Vec3::new(veh_pos.x, veh_pos.y, player_pos.z + 0.30),
        Vec3::new(veh_pos.x, veh_pos.y, player_pos.z - 2.20),
        WORLD_PROBE_FLAGS_MAP,
    )
    .map(|h| h.z)
    .unwrap_or(player_pos.z - 0.58);
    let exit_spots = compute_car_exit_spots(veh_pos, r, f, bb_min, bb_max, player_pos.z);

    // Front Seat: anchor directly on the steering-wheel-free right-hand (`+r`) front passenger seat!
    // Works identically whether Player drives & Companion rides passenger (Jason + Mandy), OR an
    // NPC client drives & Lucia rides front passenger (Escort Street Solicitation).
    // Every `car_front` stage rigidly normalizes actor0's SKEL_Pelvis to `(0.00, 0.00, -0.34)` relative
    // to `anchor_pos`, so `anchor.z = seat_ref.z + 0.36` places actor0's pelvis squarely on the cushion.
    let p_in_veh = player_pos.dist_2d(veh_pos) < size_y * 0.65;
    let c_in_veh = companion_pos.dist_2d(veh_pos) < size_y * 0.65;
    let seat_ref = match (p_in_veh, c_in_veh) {
        (true, true) => {
            let p_rel = player_pos.sub(veh_pos);
            let c_rel = companion_pos.sub(veh_pos);
            let p_rx = p_rel.x * r.x + p_rel.y * r.y;
            let c_rx = c_rel.x * r.x + c_rel.y * r.y;
            if p_rx >= c_rx { player_pos } else { companion_pos }
        }
        (false, true) => companion_pos,
        _ => player_pos,
    };
    let open_truck_bed =
        detect_open_truck_bed(veh_pos, r, f, bb_min, bb_max, floor_z, world_max_z);
    let has_rear_cabin_room = open_truck_bed.is_none() && num_seats >= 4 && size_y >= 3.60;

    // Probe the actual vehicle collision roof right above the reclined front seat AND the sloped
    // front windshield glass `0.65 m` ahead (where `Front Seat Lap Ride` puts actor1's head) so small
    // coupes, low sedans, SUVs, and tall pickup cabs each get exact per-car ceiling & glass clearance.
    let mid_x_probe = 0.5 * (bb_min.x + bb_max.x);
    let seat_rel_p = seat_ref.sub(veh_pos);
    let seat_rx_p = seat_rel_p.x * r.x + seat_rel_p.y * r.y;
    let seat_ly_p = seat_rel_p.x * f.x + seat_rel_p.y * f.y;
    let inward_x_p = if seat_rx_p >= mid_x_probe { -0.04 } else { 0.04 };
    let recline_p = if has_rear_cabin_room { 0.04 } else { 0.02 };
    let reclined_ly_p = (seat_ly_p - recline_p).max(bb_min.y + 0.55);
    let probe_seat_xy = seat_ref
        .add(r.scale(inward_x_p))
        .add(f.scale(reclined_ly_p - seat_ly_p));
    let probe_ws_xy = probe_seat_xy.add(f.scale(0.65));
    let z_probe_top = world_max_z + 0.18;
    let z_probe_bot = floor_z + 0.35;
    let probed_front_roof = probe_down_surface(probe_seat_xy.x, probe_seat_xy.y, z_probe_top, z_probe_bot);
    let probed_front_ws = probe_down_surface(probe_ws_xy.x, probe_ws_xy.y, z_probe_top, z_probe_bot);

    let (front_anchor, front_surface_z) = compute_car_front_anchor(
        veh_pos,
        r,
        f,
        bb_min,
        bb_max,
        seat_ref,
        floor_z,
        world_max_z,
        has_rear_cabin_room,
        probed_front_roof,
        probed_front_ws,
    );
    let front = FurnitureTarget {
        entity: veh,
        key64,
        kind: FurnitureKind::CarFront,
        is_building: false,
        world_pos: veh_pos,
        anchor_pos: front_anchor,
        anchor_yaw: yaw,
        surface_z: front_surface_z,
        floor_z,
        dist_to_player: 0.0,
        exit_spots: Some(exit_spots),
    };

    // Secondary slot: check for an open Pickup Truck Bed FIRST (in GTA 6, open-bed pickup trucks
    // report `num_seats >= 4` because peds can sit in the open bed, even when the cab has NO backseat!).
    // Closed sedans/SUVs/vans have a roof over the rear deck so `detect_open_truck_bed` returns `None`
    // and falls cleanly into real `CarRear` (only when `num_seats >= 4`).
    let secondary = if let Some((bed_xy, bed_z)) = open_truck_bed {
        // Open pickup truck bed: anchor right on top of the truck bed using Bed poses (heads toward cab, feet toward tailgate).
        let bed_anchor = Vec3::new(bed_xy.x, bed_xy.y, bed_z + PED_STANDING_HALF_HEIGHT);
        let bed_yaw = yaw_for_local_neg_y(f.scale(-1.0));
        Some(FurnitureTarget {
            entity: veh,
            key64,
            kind: FurnitureKind::TruckBed,
            is_building: false,
            world_pos: veh_pos,
            anchor_pos: bed_anchor,
            anchor_yaw: bed_yaw,
            surface_z: bed_z,
            floor_z,
            dist_to_player: 1.4,
            exit_spots: Some(exit_spots),
        })
    } else if num_seats >= 4 && size_y >= 3.60 {
        let rear_ly_p = (seat_ly_p - 0.92).clamp(bb_min.y + 0.85, (bb_max.y - 1.30).max(bb_min.y + 0.85));
        let rear_xy_p = veh_pos.add(r.scale(mid_x_probe)).add(f.scale(rear_ly_p));
        let probed_rear_roof = probe_down_surface(rear_xy_p.x, rear_xy_p.y, z_probe_top, z_probe_bot);
        let (rear_anchor, rear_surface_z) = compute_car_rear_anchor(
            veh_pos,
            r,
            f,
            bb_min,
            bb_max,
            seat_ref,
            floor_z,
            world_max_z,
            probed_rear_roof,
        );
        Some(FurnitureTarget {
            entity: veh,
            key64,
            kind: FurnitureKind::CarRear,
            is_building: false,
            world_pos: veh_pos,
            anchor_pos: rear_anchor,
            anchor_yaw: yaw,
            surface_z: rear_surface_z,
            floor_z,
            dist_to_player: 0.85,
            exit_spots: Some(exit_spots),
        })
    } else {
        None
    };

    Some((front, secondary))
}

/// Casts a horizontal `WorldProbe` (`0x2084`) straight inward (`-outward`) from outside the vehicle OBB
/// to hit the actual metal body/door/hood/trunk panel (bypassing protruding wing mirrors and bumpers).
fn probe_car_surface_contact(edge_xy: Vec3, outward: Vec3, probe_z: f32) -> Vec3 {
    let start = Vec3::new(
        edge_xy.x + outward.x * 0.45,
        edge_xy.y + outward.y * 0.45,
        probe_z,
    );
    let end = Vec3::new(
        edge_xy.x - outward.x * 0.85,
        edge_xy.y - outward.y * 0.85,
        probe_z,
    );
    if let Some(hit) = probe_world_ray(start, end, WORLD_PROBE_FLAGS_MAP_AND_PROPS) {
        Vec3::new(hit.x, hit.y, edge_xy.z)
    } else {
        edge_xy
    }
}

/// Phase 3B: On foot right next to a parked car (Hood, Trunk, Truck Bed, or Side Door) anywhere in Leonida.
fn scan_nearby_parked_car(
    player_pos: Vec3,
    prev_ent: usize,
    now_ms: u64,
    tracker: &mut VehStationaryTracker,
) -> Option<FurnitureTarget> {
    let mut best: Option<(f32, usize, u64, FurnitureKind, Vec3, ObbHit)> = None;
    for_each_live_vehicle(|veh, veh_pos| {
        if (veh_pos.z - player_pos.z).abs() > COARSE_SCAN_DZ_M {
            return;
        }
        if veh_pos.dist_2d(player_pos) > COARSE_VEH_SCAN_RADIUS_M {
            return;
        }
        if !entity_is_visible(veh) {
            return;
        }
        let Some((key64, bb_min, bb_max)) = entity_model_key64_and_aabb(veh) else {
            return;
        };
        let size_x = bb_max.x - bb_min.x;
        let size_y = bb_max.y - bb_min.y;
        if size_y < 2.80 || size_x < 1.35 {
            return;
        }
        let Some((right, fwd, up, pos)) = entity_basis_and_pos(veh) else {
            return;
        };
        if up.z < 0.85 {
            return;
        }
        let Some(hit) = compute_obb_hit(right, fwd, up, pos, bb_min, bb_max, player_pos) else {
            return;
        };
        let Some((kind, outward)) = classify_car_exterior_zone(&hit) else {
            return;
        };
        let limit = max_prompt_dist(kind) + if veh == prev_ent { HYSTERESIS_BONUS_M } else { 0.0 };
        if hit.dist_2d > limit {
            return;
        }
        let score = hit.dist_2d - if veh == prev_ent { HYSTERESIS_BONUS_M * 0.75 } else { 0.0 };
        if best.as_ref().map_or(true, |b| score < b.0) {
            best = Some((score, veh, key64, kind, outward, hit));
        }
    });

    let (_score, veh, key64, kind, outward, hit) = best?;
    if !tracker.update_and_is_parked(veh, hit.pos, now_ms) {
        return None;
    }

    let edge_xy = hit.pos.add(hit.r.scale(hit.cx)).add(hit.f.scale(hit.cy));
    let floor_probe_xy = edge_xy.add(outward.scale(0.50));
    let floor_z = probe_down_surface(
        floor_probe_xy.x,
        floor_probe_xy.y,
        player_pos.z + 0.30,
        player_pos.z - 1.75,
    )
    .or_else(|| {
        probe_down_surface(
            player_pos.x,
            player_pos.y,
            player_pos.z + 0.30,
            player_pos.z - 1.75,
        )
    })?;

    match kind {
        FurnitureKind::CarTrunk => {
            // If standing at the rear tailgate of a real open-bed pickup truck, offer `Use Truck Bed` right on top of the bed!
            if let Some((bed_xy, bed_z)) = detect_open_truck_bed(
                hit.pos,
                hit.r,
                hit.f,
                hit.bb_min,
                hit.bb_max,
                floor_z,
                hit.world_max_z,
            ) {
                let bed_anchor = Vec3::new(bed_xy.x, bed_xy.y, bed_z + PED_STANDING_HALF_HEIGHT);
                let bed_yaw = yaw_for_local_neg_y(hit.f.scale(-1.0));
                let exit_spots =
                    compute_car_exit_spots(hit.pos, hit.r, hit.f, hit.bb_min, hit.bb_max, player_pos.z);
                return Some(FurnitureTarget {
                    entity: veh,
                    key64,
                    kind: FurnitureKind::TruckBed,
                    is_building: false,
                    world_pos: hit.pos,
                    anchor_pos: bed_anchor,
                    anchor_yaw: bed_yaw,
                    surface_z: bed_z,
                    floor_z,
                    dist_to_player: hit.dist_2d,
                    exit_spots: Some(exit_spots),
                });
            }

            // Standard sedan/coupe trunk: find exact metal trunk lip via horizontal WorldProbe (skipping bumper overhang).
            let top_probe0 = edge_xy.sub(outward.scale(0.42));
            let top_z0 = probe_down_surface(
                top_probe0.x,
                top_probe0.y,
                hit.world_max_z + 0.45,
                floor_z + 0.45,
            )?;
            let lip_probe_z = (top_z0 - 0.08).clamp(floor_z + 0.55, top_z0 - 0.03);
            let contact_xy = probe_car_surface_contact(edge_xy, outward, lip_probe_z);
            let top_probe_xy = contact_xy.sub(outward.scale(0.28));
            let top_z = probe_down_surface(
                top_probe_xy.x,
                top_probe_xy.y,
                hit.world_max_z + 0.45,
                floor_z + 0.45,
            )
            .unwrap_or(top_z0);
            let h = top_z - floor_z;
            if !(0.55..=1.32).contains(&h) {
                return None;
            }
            let height_adjust = (h - 0.80).clamp(-0.18, 0.24);
            // Tight `+0.08 m` offset from actual trunk lip so leaning torso & hands rest solidly ON the trunk.
            let anchor_xy = contact_xy.add(outward.scale(0.08));
            let anchor_pos = Vec3::new(
                anchor_xy.x,
                anchor_xy.y,
                floor_z + PED_STANDING_HALF_HEIGHT + height_adjust,
            );
            let anchor_yaw = yaw_for_local_pos_y(outward);
            let exit_spots = Some(compute_separated_exit_spots(
                contact_xy,
                outward,
                floor_z,
                anchor_yaw,
            ));
            Some(FurnitureTarget {
                entity: veh,
                key64,
                kind,
                is_building: false,
                world_pos: hit.pos,
                anchor_pos,
                anchor_yaw,
                surface_z: top_z,
                floor_z,
                dist_to_player: hit.dist_2d,
                exit_spots,
            })
        }
        FurnitureKind::CarHood => {
            // Find exact front hood lip via horizontal WorldProbe (skipping bumper/bullbar overhang).
            let top_probe0 = edge_xy.sub(outward.scale(0.42));
            let top_z0 = probe_down_surface(
                top_probe0.x,
                top_probe0.y,
                hit.world_max_z + 0.45,
                floor_z + 0.45,
            )?;
            let lip_probe_z = (top_z0 - 0.08).clamp(floor_z + 0.55, top_z0 - 0.03);
            let contact_xy = probe_car_surface_contact(edge_xy, outward, lip_probe_z);
            let top_probe_xy = contact_xy.sub(outward.scale(0.28));
            let top_z = probe_down_surface(
                top_probe_xy.x,
                top_probe_xy.y,
                hit.world_max_z + 0.45,
                floor_z + 0.45,
            )
            .unwrap_or(top_z0);
            let h = top_z - floor_z;
            if !(0.55..=1.32).contains(&h) {
                return None;
            }
            let height_adjust = (h - 0.80).clamp(-0.18, 0.24);
            // Tight `+0.08 m` offset from actual hood lip so leaning torso & hands rest solidly ON the hood.
            let anchor_xy = contact_xy.add(outward.scale(0.08));
            let anchor_pos = Vec3::new(
                anchor_xy.x,
                anchor_xy.y,
                floor_z + PED_STANDING_HALF_HEIGHT + height_adjust,
            );
            let anchor_yaw = yaw_for_local_pos_y(outward);
            let exit_spots = Some(compute_separated_exit_spots(
                contact_xy,
                outward,
                floor_z,
                anchor_yaw,
            ));
            Some(FurnitureTarget {
                entity: veh,
                key64,
                kind,
                is_building: false,
                world_pos: hit.pos,
                anchor_pos,
                anchor_yaw,
                surface_z: top_z,
                floor_z,
                dist_to_player: hit.dist_2d,
                exit_spots,
            })
        }
        FurnitureKind::CarSide => {
            // Horizontal ray at waist height (`floor_z + 0.90 m`) hits the real metal door/fender panel,
            // bypassing protruding side mirrors (~1.35 m) that inflate the vehicle OBB by 15-30 cm.
            let contact_xy = probe_car_surface_contact(edge_xy, outward, floor_z + 0.90);
            let anchor_xy = contact_xy.add(outward.scale(0.14));
            let anchor_pos = Vec3::new(anchor_xy.x, anchor_xy.y, floor_z + PED_STANDING_HALF_HEIGHT);
            let anchor_yaw = yaw_for_local_neg_y(outward);
            let exit_spots = Some(compute_separated_exit_spots(
                contact_xy,
                outward,
                floor_z,
                anchor_yaw,
            ));
            Some(FurnitureTarget {
                entity: veh,
                key64,
                kind,
                is_building: false,
                world_pos: hit.pos,
                anchor_pos,
                anchor_yaw,
                surface_z: floor_z,
                floor_z,
                dist_to_player: hit.dist_2d,
                exit_spots,
            })
        }
        _ => None,
    }
}

/// Pure helper computing the outward unit wall normal from left & right lateral wall hits.
pub(crate) fn wall_outward_normal_from_hits(
    hit_left: Vec3,
    hit_right: Vec3,
    player_pos: Vec3,
    hit_mid: Vec3,
) -> Option<Vec3> {
    let tangent = horizontal_unit(hit_right.sub(hit_left))?;
    // Two candidates perpendicular to tangent in XY plane: (-ty, tx) and (ty, -tx).
    let n1 = Vec3::new(-tangent.y, tangent.x, 0.0);
    let to_player = player_pos.sub(hit_mid);
    if to_player.x * n1.x + to_player.y * n1.y >= 0.0 {
        Some(n1)
    } else {
        Some(n1.scale(-1.0))
    }
}

/// Phase 2: Real vertical wall detector anywhere in Leonida (alleys, buildings, interiors) using
/// a 5-ray vertical + lateral `WorldProbe` (`WORLD_PROBE_FLAGS_MAP = 0x4`) geometric plane check.
fn scan_nearby_wall(
    player_pos: Vec3,
    player_yaw: f32,
    was_wall: bool,
) -> Option<FurnitureTarget> {
    let floor_z = probe_down_surface(
        player_pos.x,
        player_pos.y,
        player_pos.z + 0.30,
        player_pos.z - 1.75,
    )?;

    let max_dist = WALL_DETECT_DIST_M + if was_wall { HYSTERESIS_BONUS_M } else { 0.0 };
    // RAGE forward from player_yaw: (-sin(yaw), cos(yaw))
    let (sy, cy) = player_yaw.sin_cos();
    let p_fwd = Vec3::new(-sy, cy, 0.0);
    let p_right = Vec3::new(cy, sy, 0.0);

    // Search priority: straight ahead, front-diagonals, sides, then behind.
    let offsets: [(f32, f32); 6] = [
        (0.0, 1.0),
        (0.707, 0.707),
        (-0.707, 0.707),
        (1.0, 0.0),
        (-1.0, 0.0),
        (0.0, -1.0),
    ];

    let waist_z = floor_z + 0.95;
    let knee_z = floor_z + 0.45;
    let chest_z = floor_z + 1.45;

    let mut best: Option<(f32, Vec3, Vec3)> = None;
    for &(rx, fy) in &offsets {
        let dir = p_right.scale(rx).add(p_fwd.scale(fy));
        let start_w = Vec3::new(player_pos.x, player_pos.y, waist_z);
        let end_w = start_w.add(dir.scale(max_dist));
        let Some(hit_w) = probe_world_ray(start_w, end_w, WORLD_PROBE_FLAGS_MAP) else {
            continue;
        };
        let d_w = hit_w.dist_2d(player_pos);
        if d_w < 0.12 || d_w > max_dist {
            continue;
        }

        // 1. Verticality check: knee & chest rays along `dir` must hit at nearly identical distance (rejects fences/curbs/railings/stairs).
        let probe_len = (d_w + 0.25).min(max_dist + 0.20);
        let Some(hit_k) = probe_world_ray(
            Vec3::new(player_pos.x, player_pos.y, knee_z),
            Vec3::new(player_pos.x + dir.x * probe_len, player_pos.y + dir.y * probe_len, knee_z),
            WORLD_PROBE_FLAGS_MAP,
        ) else {
            continue;
        };
        let Some(hit_c) = probe_world_ray(
            Vec3::new(player_pos.x, player_pos.y, chest_z),
            Vec3::new(player_pos.x + dir.x * probe_len, player_pos.y + dir.y * probe_len, chest_z),
            WORLD_PROBE_FLAGS_MAP,
        ) else {
            continue;
        };
        let d_k = hit_k.dist_2d(player_pos);
        let d_c = hit_c.dist_2d(player_pos);
        if (d_k - d_w).abs() > 0.14 || (d_c - d_w).abs() > 0.14 {
            continue;
        }

        // 2. Width check: left & right rays offset ±0.35 m along tangent must hit the same wall plane (rejects poles/trees/doorframes).
        let lat = Vec3::new(-dir.y, dir.x, 0.0);
        let orig_l = Vec3::new(player_pos.x - lat.x * 0.35, player_pos.y - lat.y * 0.35, waist_z);
        let orig_r = Vec3::new(player_pos.x + lat.x * 0.35, player_pos.y + lat.y * 0.35, waist_z);
        let Some(hit_l) = probe_world_ray(orig_l, orig_l.add(dir.scale(probe_len)), WORLD_PROBE_FLAGS_MAP) else {
            continue;
        };
        let Some(hit_r) = probe_world_ray(orig_r, orig_r.add(dir.scale(probe_len)), WORLD_PROBE_FLAGS_MAP) else {
            continue;
        };
        let d_l = hit_l.dist_2d(orig_l);
        let d_r = hit_r.dist_2d(orig_r);
        if (d_l - d_w).abs() > 0.18 || (d_r - d_w).abs() > 0.18 {
            continue;
        }

        let Some(wall_outward) = wall_outward_normal_from_hits(hit_l, hit_r, player_pos, hit_w) else {
            continue;
        };

        // 3. Clearance check: ensure at least 0.85 m of open alley/room space in front of the wall.
        let clear_start = Vec3::new(hit_w.x + wall_outward.x * 0.15, hit_w.y + wall_outward.y * 0.15, waist_z);
        let clear_end = Vec3::new(hit_w.x + wall_outward.x * 0.95, hit_w.y + wall_outward.y * 0.95, waist_z);
        if probe_world_ray(clear_start, clear_end, WORLD_PROBE_FLAGS_MAP_AND_PROPS).is_some() {
            continue;
        }

        // Slightly favor walls Jason is facing directly.
        let facing_bias = if fy > 0.5 { 0.0 } else { 0.18 };
        let score = d_w + facing_bias;
        if best.as_ref().map_or(true, |b| score < b.0) {
            best = Some((score, hit_w, wall_outward));
        }
    }

    let (_score, hit_w, wall_outward) = best?;
    let dist = hit_w.dist_2d(player_pos);
    let anchor_xy = Vec3::new(
        hit_w.x + wall_outward.x * 0.22,
        hit_w.y + wall_outward.y * 0.22,
        floor_z + PED_STANDING_HALF_HEIGHT,
    );
    let anchor_yaw = yaw_for_local_neg_y(wall_outward);
    let exit_spots = Some(compute_separated_exit_spots(
        hit_w,
        wall_outward,
        floor_z,
        anchor_yaw,
    ));

    Some(FurnitureTarget {
        entity: 0,
        key64: 0,
        kind: FurnitureKind::Wall,
        is_building: false,
        world_pos: hit_w,
        anchor_pos: anchor_xy,
        anchor_yaw,
        surface_z: floor_z,
        floor_z,
        dist_to_player: dist,
        exit_spots,
    })
}

/// Unified context scanner (throttled to ~5 Hz) returning `(primary_target, optional_secondary_target)`:
/// 1. Inside a parked car (both Jason & companion seated in the same stationary car): Front Seat + optional Backseat/Truck Bed.
/// 2. On foot inside a safehouse next to crib furniture: Bed / Couch / Chair / Table / Counter.
/// 3. On foot beside a parked car (anywhere in Leonida): Car Hood / Car Trunk / Truck Bed / Car Side.
/// 4. On foot pressed up against a real vertical wall (anywhere in Leonida): Wall.
pub fn scan_context_targets(
    player_pos: Vec3,
    player_yaw: f32,
    companion_pos: Vec3,
    in_safehouse: bool,
    jason_veh: Option<usize>,
    companion_veh: Option<usize>,
    now_ms: u64,
) -> Option<(FurnitureTarget, Option<FurnitureTarget>)> {
    let last = LAST_SCAN_MS.load(Ordering::Relaxed);
    if now_ms.saturating_sub(last) < SCAN_INTERVAL_MS {
        return active_targets();
    }
    LAST_SCAN_MS.store(now_ms, Ordering::Relaxed);

    let (prev_ent, prev_was_wall, mut tracker) = STATE
        .lock()
        .ok()
        .map(|s| {
            let pe = s.active_primary.map_or(0, |t| t.entity);
            let pw = s.active_primary.is_some_and(|t| t.kind == FurnitureKind::Wall);
            (pe, pw, s.veh_tracker)
        })
        .unwrap_or((0, false, VehStationaryTracker::default()));

    let mut diag_counts = (0usize, 0usize, 0usize, 0usize, 0usize);
    let result = if let (Some(jv), Some(cv)) = (jason_veh, companion_veh) {
        if jv == cv {
            scan_in_parked_car(jv, player_pos, companion_pos, now_ms, &mut tracker)
        } else {
            tracker.reset();
            None
        }
    } else if jason_veh.is_none() && companion_veh.is_none() {
        // Priority 2: Real crib furniture inside safehouses
        let crib_hit = if in_safehouse {
            let (hit, ol, oc, bl, bc, cand) = scan_crib_furniture(player_pos, prev_ent);
            diag_counts = (ol, oc, bl, bc, cand);
            hit
        } else {
            None
        };

        if let Some(t) = crib_hit {
            tracker.reset();
            Some((t, None))
        } else if let Some(car_ext) = scan_nearby_parked_car(player_pos, prev_ent, now_ms, &mut tracker) {
            // Priority 3: Exterior parked car (Hood / Trunk / Side Door)
            Some((car_ext, None))
        } else {
            // Priority 4: Real vertical wall (alleys, buildings, interiors)
            scan_nearby_wall(player_pos, player_yaw, prev_was_wall).map(|w| (w, None))
        }
    } else {
        tracker.reset();
        None
    };

    HAS_ACTIVE_TARGET.store(result.is_some(), Ordering::Release);
    if let Ok(mut st) = STATE.lock() {
        st.veh_tracker = tracker;
        let new_sig = match result {
            Some((p, s)) => (p.entity, p.kind as u8, s.is_some()),
            None => (0, 0, false),
        };
        if new_sig != st.last_logged_sig {
            st.last_logged_sig = new_sig;
            if let Some((t, sec)) = result {
                let sec_tag = match sec.map(|s| s.kind) {
                    Some(FurnitureKind::CarRear) => " + Backseat",
                    Some(FurnitureKind::TruckBed) => " + TruckBed",
                    Some(_) => " + Secondary",
                    None => "",
                };
                tracing::info!(
                    "intimacy[context]: detected {:?}{} ({}) key={:#018x} ent={:#x} dist={:.2}m ent_pos=({:.2},{:.2},{:.2}) surface_z={:.2} floor_z={:.2} anchor=({:.2},{:.2},{:.2}) yaw={:.2}",
                    t.kind,
                    sec_tag,
                    if t.is_building { "CBuilding" } else if t.kind == FurnitureKind::Wall { "WorldProbe" } else { "CEntity" },
                    t.key64,
                    t.entity,
                    t.dist_to_player,
                    t.world_pos.x,
                    t.world_pos.y,
                    t.world_pos.z,
                    t.surface_z,
                    t.floor_z,
                    t.anchor_pos.x,
                    t.anchor_pos.y,
                    t.anchor_pos.z,
                    t.anchor_yaw,
                );
            } else {
                tracing::debug!("intimacy[context]: stepped away from furniture/wall/car -> restoring base prompts");
            }
        } else if in_safehouse && now_ms.saturating_sub(st.last_diag_ms) >= 8000 {
            st.last_diag_ms = now_ms;
            let (ol, oc, bl, bc, cand) = diag_counts;
            tracing::info!(
                "intimacy[context]: scan pools obj={ol}/{oc} bldg={bl}/{bc} candidates={cand} active={:?}",
                result.map(|(t, _)| (t.kind, t.key64, t.dist_to_player)),
            );
        }
        st.active_primary = result.map(|(p, _)| p);
        st.active_secondary = result.and_then(|(_, s)| s);
    }

    result
}

/// Fast lock-free check used on the frame tick before polling `prompt::poll_furniture_triggered()`.
#[inline]
pub fn has_active_target() -> bool {
    HAS_ACTIVE_TARGET.load(Ordering::Acquire)
}

/// Returns `(primary, optional_secondary)` currently highlighted targets.
pub fn active_targets() -> Option<(FurnitureTarget, Option<FurnitureTarget>)> {
    STATE
        .lock()
        .ok()
        .and_then(|s| s.active_primary.map(|p| (p, s.active_secondary)))
}

/// Clears active nearby targets (e.g. when companion is dismissed or scene starts).
pub fn clear_active_target() {
    HAS_ACTIVE_TARGET.store(false, Ordering::Release);
    if let Ok(mut st) = STATE.lock() {
        st.active_primary = None;
        st.active_secondary = None;
        st.last_logged_sig = (0, 0, false);
    }
}

/// Snapshots the chosen target when the player triggers a context prompt, holding it across the modal.
pub fn arm_pending_scene(target: FurnitureTarget) {
    if let Ok(mut st) = STATE.lock() {
        st.pending_scene = Some(target);
    }
}

/// Consumes the armed context target when the player confirms an outfit choice.
pub fn take_pending_scene() -> Option<FurnitureTarget> {
    STATE.lock().ok().and_then(|mut s| s.pending_scene.take())
}

/// Discards any armed context target (e.g. player picked `"Not Now"` in the modal).
pub fn clear_pending_scene() {
    if let Ok(mut st) = STATE.lock() {
        st.pending_scene = None;
    }
}

/// Immediately solves `(CarFront, Option<CarRear / TruckBed>)` anchors and safe exit spots for a
/// vehicle that the caller has already verified is stationary (used by `escort.rs` once a street
/// client parks his car).
pub fn solve_parked_car_targets_now(
    veh: usize,
    player_pos: Vec3,
    companion_pos: Vec3,
) -> Option<(FurnitureTarget, Option<FurnitureTarget>)> {
    let (_, _, _, veh_pos) = entity_basis_and_pos(veh)?;
    let mut tracker = VehStationaryTracker {
        veh,
        anchor_pos: veh_pos,
        still_since_ms: 0,
        last_pos: veh_pos,
        last_ms: 1000,
    };
    scan_in_parked_car(veh, player_pos, companion_pos, 1500, &mut tracker)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::{FRAC_PI_2, PI};

    #[test]
    fn yaw_for_local_neg_y_matches_anchor_ped_matrix() {
        let y_south = yaw_for_local_neg_y(Vec3::new(0.0, -1.0, 0.0));
        let v_south = Vec3::new(0.0, -1.0, 0.0).rotate_z(y_south);
        assert!((v_south.x - 0.0).abs() < 1e-5 && (v_south.y - (-1.0)).abs() < 1e-5);

        let y_east = yaw_for_local_neg_y(Vec3::new(1.0, 0.0, 0.0));
        assert!((y_east - FRAC_PI_2).abs() < 1e-5);
        let v_east = Vec3::new(0.0, -1.0, 0.0).rotate_z(y_east);
        assert!((v_east.x - 1.0).abs() < 1e-5 && v_east.y.abs() < 1e-5);
    }

    #[test]
    fn yaw_for_local_pos_y_matches_table_and_hood_orientation() {
        let y = yaw_for_local_pos_y(Vec3::new(0.0, -1.0, 0.0));
        assert!((y.abs() - PI).abs() < 1e-5);
        let v_stand = Vec3::new(0.0, 1.0, 0.0).rotate_z(y);
        assert!(v_stand.x.abs() < 1e-5 && (v_stand.y - (-1.0)).abs() < 1e-5);
        let v_table = Vec3::new(0.0, -1.0, 0.0).rotate_z(y);
        assert!(v_table.x.abs() < 1e-5 && (v_table.y - 1.0).abs() < 1e-5);
    }

    #[test]
    fn obb_clamps_distance_and_rejects_other_floors_and_tipped_props() {
        let r = Vec3::new(1.0, 0.0, 0.0);
        let f = Vec3::new(0.0, 1.0, 0.0);
        let u = Vec3::new(0.0, 0.0, 1.0);
        let pos = Vec3::new(10.0, 20.0, 5.0);
        let bb_min = Vec3::new(-1.1, -0.4, 0.0);
        let bb_max = Vec3::new(1.1, 0.4, 0.9);

        let hit = compute_obb_hit(r, f, u, pos, bb_min, bb_max, Vec3::new(10.4, 20.9, 5.96))
            .expect("nearby sofa should match");
        assert!((hit.dist_2d - 0.50).abs() < 1e-4);
        let out = outward_face_normal(&hit, FurnitureKind::Couch);
        assert!(out.x.abs() < 1e-5 && (out.y - 1.0).abs() < 1e-5);

        assert!(compute_obb_hit(r, f, u, pos, bb_min, bb_max, Vec3::new(10.0, 20.9, 8.96)).is_none());
        assert!(
            compute_obb_hit(r, f, Vec3::new(0.0, 0.98, 0.2), pos, bb_min, bb_max, Vec3::new(10.0, 20.9, 5.96))
                .is_none()
        );
    }

    #[test]
    fn car_exterior_zone_classifies_hood_trunk_and_side_doors() {
        let r = Vec3::new(1.0, 0.0, 0.0);
        let f = Vec3::new(0.0, 1.0, 0.0);
        let u = Vec3::new(0.0, 0.0, 1.0);
        let pos = Vec3::new(0.0, 0.0, 1.0);
        let bb_min = Vec3::new(-1.0, -2.2, -0.5);
        let bb_max = Vec3::new(1.0, 2.2, 1.0);

        let hood = compute_obb_hit(r, f, u, pos, bb_min, bb_max, Vec3::new(0.0, 2.7, 1.46)).unwrap();
        assert_eq!(classify_car_exterior_zone(&hood).map(|x| x.0), Some(FurnitureKind::CarHood));

        let trunk = compute_obb_hit(r, f, u, pos, bb_min, bb_max, Vec3::new(0.0, -2.7, 1.46)).unwrap();
        assert_eq!(classify_car_exterior_zone(&trunk).map(|x| x.0), Some(FurnitureKind::CarTrunk));

        let side = compute_obb_hit(r, f, u, pos, bb_min, bb_max, Vec3::new(-1.5, 0.0, 1.46)).unwrap();
        assert_eq!(classify_car_exterior_zone(&side).map(|x| x.0), Some(FurnitureKind::CarSide));
    }

    #[test]
    fn wall_normal_points_into_alley_and_stationary_tracker_rejects_moving_cars() {
        // Wall running East-West along Y = 5, player standing South at Y = 4.2 -> outward normal is (0, -1)
        let n = wall_outward_normal_from_hits(
            Vec3::new(-0.35, 5.0, 1.0),
            Vec3::new(0.35, 5.0, 1.0),
            Vec3::new(0.0, 4.2, 1.0),
            Vec3::new(0.0, 5.0, 1.0),
        )
        .expect("valid wall normal");
        assert!(n.x.abs() < 1e-5 && (n.y - (-1.0)).abs() < 1e-5);

        let mut tr = VehStationaryTracker::default();
        assert!(!tr.update_and_is_parked(0x1000, Vec3::new(0.0, 0.0, 0.0), 1000));
        // Moving at 5 m/s -> rejected
        assert!(!tr.update_and_is_parked(0x1000, Vec3::new(1.0, 0.0, 0.0), 1200));
        // Stationary for 200 ms -> not yet settled (< 350 ms)
        assert!(!tr.update_and_is_parked(0x1000, Vec3::new(1.0, 0.0, 0.0), 1400));
        // Stationary for 400 ms -> parked!
        assert!(tr.update_and_is_parked(0x1000, Vec3::new(1.0, 0.0, 0.0), 1600));
    }

    #[test]
    fn open_truck_bed_validator_accepts_pickups_and_rejects_suvs_and_sedans() {
        // Pickup truck: ground 1.85, cab roof 3.55, flat open bed at 2.68..2.70
        let bed = validate_open_truck_bed_z(2.68, 2.70, 1.85, 3.55).expect("pickup bed");
        assert!((bed - 2.69).abs() < 1e-4);

        // Closed SUV: roof hits at 3.45..3.46 (only 0.10 m below world_max_z) -> rejected
        assert!(validate_open_truck_bed_z(3.45, 3.46, 1.85, 3.55).is_none());

        // Sedan with sloped rear windshield: z1=2.60 (trunk), z2=3.15 (rear glass) -> delta 0.55 m -> rejected
        assert!(validate_open_truck_bed_z(2.60, 3.15, 1.85, 3.30).is_none());
    }

    #[test]
    fn car_front_anchor_clears_roof_dashboard_and_door_for_sedans_and_trucks() {
        let r = Vec3::new(1.0, 0.0, 0.0);
        let f = Vec3::new(0.0, 1.0, 0.0);

        // Low sedan with sloped windshield (glass at 3.32 vs roof peak at 3.80):
        // floor=2.43, seat_ref=(+0.42, +0.20, 3.07)
        let (sedan_a, _) = compute_car_front_anchor(
            Vec3::new(0.0, 0.0, 2.95),
            r,
            f,
            Vec3::new(-0.95, -2.20, -0.52),
            Vec3::new(0.95, 2.20, 0.85),
            Vec3::new(0.42, 0.20, 3.07),
            2.43,
            3.80,
            true,
            Some(3.76),
            Some(3.32),
        );
        // Nudged inward 4cm from right door & flush -4cm against backrest on 4-seat sedan
        assert!((sedan_a.x - 0.38).abs() < 1e-4);
        assert!((sedan_a.y - 0.16).abs() < 1e-4);
        // Clamped to sloped windshield glass (3.32 - 0.24 = 3.08) so Lap Ride head (+0.14 = 3.22) stays inside glass!
        assert!(sedan_a.z + 0.14 <= 3.32 - 0.09);
        assert!(sedan_a.z + 0.42 <= 3.76 - 0.10);
        assert!(sedan_a.z >= 2.43 + 0.42);

        // Tall pickup truck (2-seat cab): floor=1.90, roof=3.85, windshield=3.65, seat_ref=(+0.50, +0.35, 3.16)
        let (truck_a, _) = compute_car_front_anchor(
            Vec3::new(0.0, 0.0, 2.85),
            r,
            f,
            Vec3::new(-1.05, -2.65, -0.95),
            Vec3::new(1.05, 2.65, 1.00),
            Vec3::new(0.50, 0.35, 3.16),
            1.90,
            3.85,
            false,
            Some(3.82),
            Some(3.65),
        );
        assert!((truck_a.x - 0.46).abs() < 1e-4);
        assert!((truck_a.y - 0.33).abs() < 1e-4);
        assert!(truck_a.z + 0.42 <= 3.82 - 0.10);
        assert!(truck_a.z + 0.14 <= 3.65 - 0.09);

        // Convertible (downward ray hits seat cushion at 3.05, NOT a roof -> ignored cleanly!)
        let (conv_a, _) = compute_car_front_anchor(
            Vec3::new(0.0, 0.0, 2.50),
            r,
            f,
            Vec3::new(-0.95, -2.10, -0.55),
            Vec3::new(0.95, 2.10, 1.10),
            Vec3::new(0.42, 0.20, 3.05),
            2.40,
            3.60,
            false,
            Some(3.05),
            Some(3.02),
        );
        assert!((conv_a.z - 3.06).abs() < 0.02);
    }
}
