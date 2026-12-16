#![doc = include_str!("../README.md")]
mod config;
mod contact;
use config::Config;
pub use contact::{Metrics, ScalarOutputs};
pub use glam::{Quat, Vec3};

pub const LENGTHS_M: [f32; 5] = [0.01229544, 0.063_497_8, 0.06591652, 0.01334326, 0.02857595];
pub const DEFAULT_CONFIG: &str = include_str!("../config.toml");
const H: f32 = 1. / 240.;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transform48 {
    pub rot: [f32; 4],
    pub pos: [f32; 3],
    pub scale: f32,
}
impl Default for Transform48 {
    fn default() -> Self {
        Self {
            rot: Quat::IDENTITY.to_array(),
            pos: [0.; 3],
            scale: 1.,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Input {
    pub base: Vec3,
    pub rotation: Quat,
    /// Accélérations monde, en m/s² et rad/s².
    pub linear_accel: Vec3,
    pub angular_accel: Vec3,
    pub entrance: Vec3,
    pub channel_rotation: Quat,
    pub channel_radius_m: f32,
    pub valid: [bool; 6],
}
impl Default for Input {
    fn default() -> Self {
        Self {
            base: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            linear_accel: Vec3::ZERO,
            angular_accel: Vec3::ZERO,
            entrance: Vec3::X,
            channel_rotation: Quat::IDENTITY,
            channel_radius_m: 0.025,
            valid: [true; 6],
        }
    }
}
impl Input {
    fn checked(mut self) -> Option<Self> {
        if !self.valid.iter().all(|&b| b)
            || ![
                self.base,
                self.entrance,
                self.linear_accel,
                self.angular_accel,
            ]
            .iter()
            .all(|v| v.is_finite() && v.abs().max_element() <= 1e5)
            || !(0.0001..=100.).contains(&self.channel_radius_m)
            || ![self.rotation, self.channel_rotation]
                .iter()
                .all(|q| (1e-10..=1e10).contains(&q.length_squared()))
        {
            return None;
        }
        self.rotation = self.rotation.normalize();
        self.channel_rotation = self.channel_rotation.normalize();
        Some(self)
    }
    fn between(self, b: Self, t: f32) -> Self {
        if self == b {
            return self;
        }
        Self {
            base: self.base.lerp(b.base, t),
            rotation: self.rotation.slerp(b.rotation, t).normalize(),
            linear_accel: self.linear_accel.lerp(b.linear_accel, t),
            angular_accel: self.angular_accel.lerp(b.angular_accel, t),
            entrance: self.entrance.lerp(b.entrance, t),
            channel_rotation: self
                .channel_rotation
                .slerp(b.channel_rotation, t)
                .normalize(),
            channel_radius_m: self.channel_radius_m
                + (b.channel_radius_m - self.channel_radius_m) * t,
            ..self
        }
    }
}

pub struct Solver {
    cfg: Config,
    prev: Option<Input>,
    phase: f64,
    ticks: u64,
    bends: [Vec3; 4],
    swing: [Vec3; 5],
    velocity: [Vec3; 5],
    pose: [Transform48; 6],
    metrics: Metrics,
    outputs: ScalarOutputs,
}
impl Default for Solver {
    fn default() -> Self {
        Self {
            cfg: Config::parse(DEFAULT_CONFIG).expect("config.toml intégré invalide"),
            prev: None,
            phase: 0.,
            ticks: 0,
            bends: [Vec3::ZERO; 4],
            swing: [Vec3::ZERO; 5],
            velocity: [Vec3::ZERO; 5],
            pose: [Transform48::default(); 6],
            metrics: Metrics::default(),
            outputs: ScalarOutputs::default(),
        }
    }
}
impl Solver {
    pub fn cached_outputs(&self) -> &ScalarOutputs {
        &self.outputs
    }
    pub fn metrics(&self) -> &Metrics {
        &self.metrics
    }
    pub fn transforms(&self) -> Option<&[Transform48; 6]> {
        self.prev.as_ref().map(|_| &self.pose)
    }
    pub fn ticks(&self) -> u64 {
        self.ticks
    }
    /// Le premier échantillon valide initialise aussi la pose pour dt = 0.
    pub fn step(&mut self, dt: f32, input: Input) {
        let Some(b) = input.checked() else {
            self.prev = None;
            self.phase = 0.;
            self.ticks = 0;
            self.bends.fill(Vec3::ZERO);
            self.swing.fill(Vec3::ZERO);
            self.velocity.fill(Vec3::ZERO);
            self.metrics = Metrics::default();
            self.outputs = ScalarOutputs::default();
            return;
        };
        let a = self.prev.unwrap_or_else(|| {
            self.solve(b, false);
            b
        });
        if dt.is_finite() && dt > 0. {
            let span = f64::from(dt.min(0.05)) * 240.;
            let end = self.phase + span;
            // Tolérance de conversion des durées f32, sans arrondir chaque frame.
            let n = (end + 0.00025).floor() as u32;
            for j in 1..=n {
                let t = ((j as f64 - self.phase) / span).clamp(0., 1.) as f32;
                self.solve(a.between(b, t), true);
                self.ticks += 1;
            }
            self.phase = end - n as f64;
        }
        self.prev = Some(b);
    }

    fn solve(&mut self, b: Input, advance: bool) {
        let mut p = [Vec3::ZERO; 6];
        let mut frame = b.rotation;
        let force = -Vec3::Z * self.cfg.gravity - b.linear_accel;
        for (i, &length) in LENGTHS_M.iter().enumerate() {
            if advance {
                let w = self.cfg.omega_0[i];
                let lever = LENGTHS_M[i..].iter().sum::<f32>() * 0.5;
                let drive = Vec3::X.cross(frame.inverse() * force) / lever
                    - frame.inverse() * b.angular_accel;
                let torque = Vec3::new(0., drive.y, drive.z);
                // Euler implicite du ressort en coordonnées locales du parent.
                let v = (self.velocity[i] + H * (torque - w * w * self.swing[i]))
                    / (1. + 2. * self.cfg.zeta[i] * w * H + (w * H).powi(2));
                self.velocity[i] = v;
                self.swing[i] += H * v;
            }
            let x = self.swing[i];
            let limit = self.cfg.cone_rad[i];
            let bend = x.normalize_or_zero() * (limit * (x.length() / limit).tanh());
            frame = (frame * Quat::from_scaled_axis(bend)).normalize();
            p[i + 1] = p[i] + length * (frame * Vec3::X);
        }
        self.constrain(b, &mut p, advance);
        frame = b.rotation;
        for i in 0..6 {
            if i < 5 {
                let from = frame * Vec3::X;
                let to = (p[i + 1] - p[i]).normalize();
                let cross = from.cross(to);
                let angle = cross.length().atan2(from.dot(to));
                let axis = cross.try_normalize().unwrap_or(frame * Vec3::Y);
                frame = (Quat::from_axis_angle(axis, angle) * frame).normalize();
            }
            if advance && frame.dot(Quat::from_array(self.pose[i].rot)) < 0. {
                frame = -frame;
            }
            self.pose[i] = Transform48 {
                rot: frame.to_array(),
                pos: (b.base + p[i]).to_array(),
                scale: 1.,
            };
        }
    }
}
