//! Vector, quaternion, and RAGE 9 skeleton delta / packed world coordinate math.
//!
//! Verified against `crSkeleton::UpdateBone` (`0x144DA4E20`..`0x144DA508C`):
//! - `q_local = q_def * q_delta`  =>  `q_delta = conj(q_def) * q_target`
//! - `t_local = t_def + rotate(q_def, t_delta * s_def)` => `t_delta = rotate(conj(q_def), t_target - t_def) / s_def`
//! - `s_local = s_def * s_delta`  =>  `s_delta = s_target / s_def`

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const ZERO: Self = Self { x: 0.0, y: 0.0, z: 0.0 };
    pub const ONE: Self = Self { x: 1.0, y: 1.0, z: 1.0 };

    #[inline]
    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    #[inline]
    pub fn add(self, o: Self) -> Self {
        Self::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }

    #[inline]
    pub fn sub(self, o: Self) -> Self {
        Self::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }

    #[inline]
    pub fn scale(self, s: f32) -> Self {
        Self::new(self.x * s, self.y * s, self.z * s)
    }

    #[inline]
    pub fn lerp(self, o: Self, t: f32) -> Self {
        Self::new(
            self.x + (o.x - self.x) * t,
            self.y + (o.y - self.y) * t,
            self.z + (o.z - self.z) * t,
        )
    }

    #[inline]
    pub fn dot(self, o: Self) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }

    #[inline]
    pub fn cross(self, o: Self) -> Self {
        Self::new(
            self.y * o.z - self.z * o.y,
            self.z * o.x - self.x * o.z,
            self.x * o.y - self.y * o.x,
        )
    }

    #[inline]
    pub fn len_sq(self) -> f32 {
        self.dot(self)
    }

    #[inline]
    pub fn dist(self, o: Self) -> f32 {
        self.sub(o).len_sq().sqrt()
    }

    #[inline]
    pub fn dist_2d(self, o: Self) -> f32 {
        let dx = self.x - o.x;
        let dy = self.y - o.y;
        (dx * dx + dy * dy).sqrt()
    }

    #[inline]
    pub fn normalize(self) -> Self {
        let l = self.len_sq().sqrt();
        if l > 1e-6 { self.scale(1.0 / l) } else { Self::new(0.0, 1.0, 0.0) }
    }

    #[inline]
    pub fn rotate_z(self, yaw: f32) -> Self {
        let (s, c) = yaw.sin_cos();
        Self::new(self.x * c - self.y * s, self.x * s + self.y * c, self.z)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quat {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub w: f32,
}

impl Default for Quat {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Quat {
    pub const IDENTITY: Self = Self { x: 0.0, y: 0.0, z: 0.0, w: 1.0 };

    #[inline]
    pub const fn new(x: f32, y: f32, z: f32, w: f32) -> Self {
        Self { x, y, z, w }
    }

    #[inline]
    pub fn from_axis_angle(axis: Vec3, rad: f32) -> Self {
        let a = axis.normalize();
        let (s, c) = (rad * 0.5).sin_cos();
        Self::new(a.x * s, a.y * s, a.z * s, c).normalize()
    }

    #[inline]
    pub fn conj(self) -> Self {
        Self::new(-self.x, -self.y, -self.z, self.w)
    }

    #[inline]
    pub fn normalize(self) -> Self {
        let n = (self.x * self.x + self.y * self.y + self.z * self.z + self.w * self.w).sqrt();
        if n > 1e-6 {
            let inv = 1.0 / n;
            Self::new(self.x * inv, self.y * inv, self.z * inv, self.w * inv)
        } else {
            Self::IDENTITY
        }
    }

    #[inline]
    pub fn mul(self, b: Self) -> Self {
        Self::new(
            self.w * b.x + self.x * b.w + self.y * b.z - self.z * b.y,
            self.w * b.y - self.x * b.z + self.y * b.w + self.z * b.x,
            self.w * b.z + self.x * b.y - self.y * b.x + self.z * b.w,
            self.w * b.w - self.x * b.x - self.y * b.y - self.z * b.z,
        )
    }

    #[inline]
    pub fn rotate_vec(self, v: Vec3) -> Vec3 {
        let qv = Vec3::new(self.x, self.y, self.z);
        let t = qv.cross(v).scale(2.0);
        v.add(t.scale(self.w)).add(qv.cross(t))
    }

    #[inline]
    pub fn slerp(self, mut b: Self, t: f32) -> Self {
        let mut dot = self.x * b.x + self.y * b.y + self.z * b.z + self.w * b.w;
        if dot < 0.0 {
            dot = -dot;
            b = Self::new(-b.x, -b.y, -b.z, -b.w);
        }
        if dot > 0.9995 {
            return Self::new(
                self.x + (b.x - self.x) * t,
                self.y + (b.y - self.y) * t,
                self.z + (b.z - self.z) * t,
                self.w + (b.w - self.w) * t,
            )
            .normalize();
        }
        let theta = dot.clamp(-1.0, 1.0).acos();
        let sin_t = theta.sin();
        let w0 = ((1.0 - t) * theta).sin() / sin_t;
        let w1 = (t * theta).sin() / sin_t;
        Self::new(
            self.x * w0 + b.x * w1,
            self.y * w0 + b.y * w1,
            self.z * w0 + b.z * w1,
            self.w * w0 + b.w * w1,
        )
        .normalize()
    }
}

/// Computes the exact RAGE 9 `crSkeleton` local-buffer delta from a bone's bind-pose default
/// (`q_def`, `t_def`, `s_def`) and desired target local transform (`q_target`, `t_target`).
#[allow(dead_code)]
#[inline]
pub fn rage_local_delta(
    q_def: Quat,
    t_def: Vec3,
    s_def: Vec3,
    q_target: Quat,
    t_target: Option<Vec3>,
) -> (Quat, Vec3) {
    let q_def_inv = q_def.normalize().conj();
    let q_delta = q_def_inv.mul(q_target.normalize()).normalize();
    let t_delta = match t_target {
        Some(tt) => {
            let diff = tt.sub(t_def);
            let unrot = q_def_inv.rotate_vec(diff);
            Vec3::new(
                if s_def.x.abs() > 1e-5 { unrot.x / s_def.x } else { unrot.x },
                if s_def.y.abs() > 1e-5 { unrot.y / s_def.y } else { unrot.y },
                if s_def.z.abs() > 1e-5 { unrot.z / s_def.z } else { unrot.z },
            )
        }
        None => Vec3::ZERO,
    };
    (q_delta, t_delta)
}

/// Lowercase joaat32 (RAGE 9 bone/name hash).
pub fn joaat32(s: &str) -> u32 {
    let mut h: u32 = 0;
    for b in s.bytes() {
        h = h.wrapping_add(u32::from(b.to_ascii_lowercase()));
        h = h.wrapping_add(h << 10);
        h ^= h >> 6;
    }
    h = h.wrapping_add(h << 3);
    h ^= h >> 11;
    h.wrapping_add(h << 15)
}

const SECTOR: f32 = 32.0;

/// Unpacks a 16-byte RAGE 9 entity/camFrame packed world position (`x + sx*32, y + sy*32, z`).
#[inline]
pub fn unpack_world_pos(raw: [u32; 4]) -> Vec3 {
    let lx = f32::from_bits(raw[0]);
    let ly = f32::from_bits(raw[1]);
    let z = f32::from_bits(raw[2]);
    let sx = (raw[3] & 0xFFFF) as i16 as f32;
    let sy = (raw[3] >> 16) as i16 as f32;
    Vec3::new(lx + sx * SECTOR, ly + sy * SECTOR, z)
}

/// Packs a world position into RAGE 9's 16-byte sector representation.
#[inline]
pub fn pack_world_pos(p: Vec3) -> [u32; 4] {
    let sx = (p.x / SECTOR).floor() as i32;
    let sy = (p.y / SECTOR).floor() as i32;
    let lx = p.x - (sx as f32) * SECTOR;
    let ly = p.y - (sy as f32) * SECTOR;
    let packed_sec = ((sx as i16 as u16) as u32) | (((sy as i16 as u16) as u32) << 16);
    [lx.to_bits(), ly.to_bits(), p.z.to_bits(), packed_sec]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joaat_matches_character_skeleton_ground_truth() {
        assert_eq!(joaat32("SKEL_ROOT"), 0x6686_685C);
        assert_eq!(joaat32("SKEL_Pelvis"), 0x8133_DE19);
        assert_eq!(joaat32("SKEL_Head"), 0x34C5_3E77);
        assert_eq!(joaat32("SKEL_L_Hand"), 0xA49B_BD43);
        assert_eq!(joaat32("SKEL_R_Hand"), 0xB35A_BA83);
    }

    #[test]
    fn rage_delta_round_trips_update_bone_formula() {
        let q_def = Quat::from_axis_angle(Vec3::new(0.2, 0.7, -0.4), 0.9);
        let t_def = Vec3::new(0.12, -0.05, 0.31);
        let s_def = Vec3::new(1.0, 1.0, 1.0);
        let q_tgt = Quat::from_axis_angle(Vec3::new(-0.5, 0.3, 0.8), 1.4);
        let t_tgt = Vec3::new(-0.22, 0.14, 0.48);

        let (q_delta, t_delta) = rage_local_delta(q_def, t_def, s_def, q_tgt, Some(t_tgt));
        // Forward formula from crSkeleton::UpdateBone (0x144DA4E20):
        let q_out = q_def.mul(q_delta).normalize();
        let t_out = t_def.add(q_def.rotate_vec(Vec3::new(
            t_delta.x * s_def.x,
            t_delta.y * s_def.y,
            t_delta.z * s_def.z,
        )));

        let dot = (q_out.x * q_tgt.x + q_out.y * q_tgt.y + q_out.z * q_tgt.z + q_out.w * q_tgt.w).abs();
        assert!((dot - 1.0).abs() < 1e-5, "quat mismatch dot={dot}");
        assert!(t_out.dist(t_tgt) < 1e-5, "trans mismatch {t_out:?} vs {t_tgt:?}");
    }

    #[test]
    fn packed_world_pos_round_trips_mandy_house() {
        let p = Vec3::new(-2221.13, -5450.35, 3.43);
        let back = unpack_world_pos(pack_world_pos(p));
        assert!(back.dist(p) < 1e-4, "{back:?} vs {p:?}");
    }
}
