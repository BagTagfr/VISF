//! Additive layer on the sampled clip, never on last frame's modified locals.
//! FR1/MR1 bind tables omit eyeballs. The recorded FacialTranslation channels
//! describe lids, squint and brows, not eye rotation. Keep the angular target
//! for neck tracking until left/right eye bindings and their axes are verified.
use crate::math::{Quat, Vec3};
use chain_ik_solver::Metrics;
use serde::Deserialize;
use std::sync::atomic::{AtomicU32, Ordering::SeqCst};

/// Optional `[chain_ik.expression]`. Angular limits in degrees, offsets in metres.
/// Spring rates are natural angular frequencies (rad/s), breathing in Hz.
#[derive(Clone, Copy, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Config {
    enabled: bool,
    depth_m: f32,
    speed_m_s: f32,
    face_rate: f32,
    gaze_rate: f32,
    neck_rate: f32,
    jaw_gain: f32,
    lid: f32,
    squint: f32,
    brow: f32,
    yaw_deg: f32,
    pitch_deg: f32,
    neck_deg: f32,
    chest_m: f32,
    shoulder_m: f32,
    rest_hz: f32,
    active_hz: f32,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            enabled: true,
            depth_m: 0.12,
            speed_m_s: 0.35,
            face_rate: 27.,
            gaze_rate: 24.,
            neck_rate: 13.,
            jaw_gain: 0.18,
            lid: 0.84,
            squint: 0.24,
            brow: 0.14,
            yaw_deg: 24.,
            pitch_deg: 16.,
            neck_deg: 1.6,
            chest_m: 0.0025,
            shoulder_m: 0.003,
            rest_hz: 0.23,
            active_hz: 0.46,
        }
    }
}

impl Config {
    pub(super) fn valid(self) -> bool {
        (0.001..=1.).contains(&self.depth_m)
            && (0.001..=10.).contains(&self.speed_m_s)
            && [self.face_rate, self.gaze_rate, self.neck_rate]
                .into_iter().all(|v| (1.0..=80.).contains(&v))
            && [self.lid, self.squint, self.brow, self.jaw_gain]
                .into_iter().all(|v| (0.0..=1.).contains(&v))
            && (0.0..=30.).contains(&self.yaw_deg)
            && (0.0..=20.).contains(&self.pitch_deg)
            && (0.0..=3.).contains(&self.neck_deg)
            && [self.chest_m, self.shoulder_m].into_iter().all(|v| (0.0..=0.008).contains(&v))
            && (0.1..=0.9).contains(&self.rest_hz)
            && (self.rest_hz..=1.).contains(&self.active_hz)
    }
}

#[derive(Default)]
struct Spring {
    x: f32,
    v: f32,
}

impl Spring {
    // Exact critical damping for a constant goal over this time step.
    fn step(&mut self, goal: f32, rate: f32, dt: f32) -> f32 {
        let delta = self.x - goal;
        let b = self.v + rate * delta;
        let decay = (-rate * dt).exp();
        self.x = goal + (delta + b * dt) * decay;
        self.v = (self.v - rate * b * dt) * decay;
        self.x
    }
}

#[derive(Default)]
pub(super) struct Controller {
    config: Config,
    depth: Spring,
    tension: Spring,
    gaze: [Spring; 2],
    neck: [Spring; 2],
    breath: Spring,
    phase: f32,
}

/// Undo the exact SKEL_Head -> mouth offset used by publish_oral_mouth_target.
pub(crate) fn partner_local(head: Vec3, origin: Vec3, yaw: f32, mouth: Vec3, rotation: Quat) -> Vec3 {
    let partner = origin.add(head.rotate_z(yaw));
    rotation.conj().rotate_vec(partner.sub(mouth)).add(Vec3::new(-0.022, 0.088, 0.))
}

/// Head-local +X up, +Y forward, +Z lateral. Ignore targets behind the head.
fn angles(target: Option<Vec3>, cfg: Config) -> [f32; 2] {
    let Some(v) = target else { return [0.; 2] };
    if v.y <= 0.001 || ![v.x, v.y, v.z].iter().all(|x| x.is_finite()) {
        return [0.; 2];
    }
    [
        v.z.atan2(v.y).to_degrees().clamp(-cfg.yaw_deg, cfg.yaw_deg),
        v.x.atan2(v.y.hypot(v.z)).to_degrees().clamp(-cfg.pitch_deg, cfg.pitch_deg),
    ]
}

#[derive(Default, Debug, Clone, Copy, PartialEq)]
pub(crate) struct Pose {
    jaw: f32,
    lid: f32,
    squint: f32,
    brow: f32,
    neck_yaw: f32,
    neck_pitch: f32,
    chest: f32,
    shoulder: f32,
}

impl Controller {
    pub(super) fn new(config: Config) -> Self {
        Self { config, ..Self::default() }
    }

    pub(super) fn configure(&mut self, config: Config) {
        self.config = config;
        if !config.enabled {
            self.reset();
            publish(Pose::default());
        }
    }

    pub(super) fn reset(&mut self) {
        *self = Self { config: self.config, ..Self::default() };
    }

    pub(super) fn step(&mut self, m: Metrics, target: Option<Vec3>, dt: f32) -> Pose {
        let c = self.config;
        if !c.enabled || m.engagement <= 0. || dt <= 0.
            || ![m.engagement, m.depth_m, m.axial_speed_m_s, dt].iter().all(|x| x.is_finite())
        {
            self.reset();
            return Pose::default();
        }
        let dt = dt.min(0.1);
        let e = m.engagement.min(1.);
        let d = (m.depth_m / c.depth_m).clamp(0., 1.);
        let speed = (m.axial_speed_m_s.abs() / c.speed_m_s).min(1.);
        let depth = self.depth.step(d, c.face_rate, dt).clamp(0., 1.);
        let peak = ((d - 0.52) / 0.48).clamp(0., 1.);
        let effort = peak * peak * (3. - 2. * peak) * (0.86 + 0.14 * speed);
        let tension = self.tension.step(effort, c.face_rate, dt).clamp(0., 1.);
        let lid = c.lid * tension;
        let [yaw, pitch] = angles(target, c);
        let visible = 1. - lid;
        let yaw = self.gaze[0].step(yaw, c.gaze_rate, dt).clamp(-c.yaw_deg, c.yaw_deg) * visible;
        let pitch = self.gaze[1].step(pitch, c.gaze_rate, dt).clamp(-c.pitch_deg, c.pitch_deg) * visible;
        // Limit the combined neck swing, including the small depth-driven nod.
        let y = yaw / 24.;
        let p = pitch / 16. - 0.35 * depth;
        let scale = c.neck_deg / y.hypot(p).max(1.);
        let ny = self.neck[0].step(y * scale, c.neck_rate, dt);
        let np = self.neck[1].step(p * scale, c.neck_rate, dt);
        let bound = (c.neck_deg / ny.hypot(np).max(1e-6)).min(1.);
        let hz = c.rest_hz + (c.active_hz - c.rest_hz) * e;
        self.phase = (self.phase + std::f32::consts::TAU * hz * dt) % std::f32::consts::TAU;
        let wave = self.breath.step(self.phase.sin(), c.neck_rate, dt).clamp(-1., 1.);
        Pose {
            jaw: e * c.jaw_gain * depth,
            lid: e * lid,
            squint: e * c.squint * tension,
            brow: e * c.brow * tension,
            neck_yaw: e * ny * bound,
            neck_pitch: e * np * bound,
            chest: e * c.chest_m * wave,
            shoulder: e * c.shoulder_m * wave,
        }
    }
}

impl Pose {
    /// Preserve Phase 1 seal, blink and the configured FaceEngine opening limit.
    pub(crate) fn face(self, jaw: &mut f32, open: f32, lid: &mut f32, squint: &mut f32, brow: &mut f32) {
        if self.jaw > 0. && open.is_finite() {
            *jaw += self.jaw * (open.clamp(-1.4, 0.) - *jaw).min(0.);
        }
        if self.lid > 0. {
            *lid = (*lid - self.lid * (1. + *lid)).clamp(-1., 0.);
        }
        if self.squint > 0. {
            *squint = (*squint + self.squint).min(1.);
        }
        if self.brow > 0. {
            *brow = (*brow + self.brow).min(1.);
        }
    }

    pub(crate) fn fallback(self, open: f32) -> f32 {
        open + self.jaw * (1. - open).max(0.)
    }

    /// Verified FR1 joaat tags. Spine +X is longitudinal, +Y anterior.
    pub(crate) fn local(self, hash: u32, mut q: Quat, mut t: Vec3) -> (Quat, Vec3) {
        match hash {
            2773294438 | 2811175402 => t.y += 0.5 * self.chest, // SKEL_Spine5/6
            4217502645 | 2972730844 => t.x += self.shoulder, // SKEL_L/R_Clavicle
            // SKEL_Neck0/1/2
            560661042 | 1594195302 | 1335352971 if self.neck_yaw != 0. || self.neck_pitch != 0. => {
                let yaw = Quat::from_axis_angle(Vec3::new(1., 0., 0.), self.neck_yaw.to_radians() / 3.);
                let pitch = Quat::from_axis_angle(Vec3::new(0., 0., 1.), -self.neck_pitch.to_radians() / 3.);
                q = q.mul(yaw).mul(pitch).normalize();
            }
            _ => {}
        }
        (q, t)
    }
}

// One writer under ChainState's mutex. Never block the FaceEngine callback.
// Reject a snapshot spanning two publications, including on scene reset.
static VERSION: AtomicU32 = AtomicU32::new(0);
static VALUES: [AtomicU32; 8] = [const { AtomicU32::new(0) }; 8];

pub(super) fn publish(p: Pose) {
    VERSION.fetch_add(1, SeqCst);
    let values = [p.jaw, p.lid, p.squint, p.brow, p.neck_yaw, p.neck_pitch, p.chest, p.shoulder];
    for (slot, x) in VALUES.iter().zip(values) {
        slot.store(x.to_bits(), SeqCst);
    }
    VERSION.fetch_add(1, SeqCst);
}

pub(crate) fn current(actor: usize) -> Option<Pose> {
    let v = VERSION.load(SeqCst);
    if v & 1 != 0 || !super::chain_ik::valid() || super::chain_ik::actor() != Some(actor) {
        return None;
    }
    let [jaw, lid, squint, brow, neck_yaw, neck_pitch, chest, shoulder] =
        VALUES.each_ref().map(|x| f32::from_bits(x.load(SeqCst)));
    let p = Pose { jaw, lid, squint, brow, neck_yaw, neck_pitch, chest, shoulder };
    (VERSION.load(SeqCst) == v && p != Pose::default()).then_some(p)
}

#[cfg(test)]
mod tests;
