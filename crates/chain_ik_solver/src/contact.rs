use super::*;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Metrics {
    pub depth_m: f32,
    pub radius_m: f32,
    pub incidence_rad: f32,
    pub axial_speed_m_s: f32,
    pub engagement: f32,
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ScalarOutputs {
    pub primary_open: f32,
    pub funnel_wrap: f32,
    pub pucker_seal: f32,
    pub part_upper: f32,
    pub part_lower: f32,
    pub lateral_stretch: f32,
    pub cheek_tension: f32,
    pub secondary_retract: [f32; 3],
}
fn smooth(t: f32) -> f32 {
    let x = t.clamp(0., 1.);
    x * x * (3. - 2. * x)
}
fn radial(v: Vec3, axis: Vec3) -> Vec3 {
    v - v.dot(axis) * axis
}

// Premier franchissement rencontré en remontant depuis l'extrémité.
// Sans intersection, retenir le point de la chaîne le plus proche du plan.
fn section(p: &[Vec3; 6], z: [f32; 6], r: [f32; 6]) -> (Vec3, f32, Vec3) {
    let tangent = |j: usize| (p[(j + 1).min(5)] - p[j.saturating_sub(1)]).normalize_or_zero();
    let mut best = f32::INFINITY;
    let mut result = (p[5], r[5], Vec3::X);
    for i in (0..5).rev() {
        let dz = z[i + 1] - z[i];
        let t = if dz.abs() < 1e-8 {
            1.
        } else {
            (-z[i] / dz).clamp(0., 1.)
        };
        let error = (z[i] + t * dz).abs();
        if error < best {
            result = (
                p[i].lerp(p[i + 1], t),
                r[i] + (r[i + 1] - r[i]) * t,
                tangent(i)
                    .lerp(tangent(i + 1), t)
                    .try_normalize()
                    .unwrap_or((p[i + 1] - p[i]).normalize()),
            );
            best = error;
        }
        if z[i] * z[i + 1] <= 0. {
            break;
        }
    }
    result
}
// Diffusion des rotations relatives dans le repère de base. La projection
// XPBD déplace les points après les cônes du ressort, donc borner ici aussi.
fn fair_chain(
    p: &mut [Vec3; 6],
    b: Input,
    c: &Config,
    history: &mut [Vec3; 4],
    contact: f32,
    init: bool,
) {
    let inv = b.rotation.inverse();
    let dirs: [Vec3; 5] = std::array::from_fn(|i| inv * (p[i + 1] - p[i]).normalize());
    let mut turns: [Vec3; 4] =
        std::array::from_fn(|i| Quat::from_rotation_arc(dirs[i], dirs[i + 1]).to_scaled_axis());
    let k = c.curvature_smooth * contact;
    for _ in 0..8 {
        let old = turns;
        let mean = old.iter().copied().sum::<Vec3>() * 0.25;
        for i in 0usize..4 {
            let neighbors = (old[i.saturating_sub(1)] + old[(i + 1).min(3)]) * 0.5;
            turns[i] = old[i].lerp(neighbors.lerp(mean, 0.5), k);
        }
    }
    // Caler la courbure moyenne sur les deux cordes base-entrée et
    // base-pointe. Leurs bras de levier dépendent des longueurs inégales.
    let origin = b.entrance - b.base;
    let reach = LENGTHS_M.iter().sum::<f32>();
    let lever = |distance: f32| {
        let mut s = 0.;
        let mut sum = 0.;
        for length in &LENGTHS_M[..4] {
            s += length;
            sum += (distance - s).max(0.);
        }
        sum / distance.max(1e-5)
    };
    let delta = lever(reach) - lever(origin.length());
    if let (Some(entry), Some(end)) = (origin.try_normalize(), p[5].try_normalize()) {
        let target = inv * Quat::from_rotation_arc(entry, end).to_scaled_axis() / delta.max(0.35);
        let mean = turns.iter().copied().sum::<Vec3>() * 0.25;
        let w = smooth(2. * k) * smooth(delta / 0.45);
        for turn in &mut turns {
            *turn += (target - mean) * w;
        }
    }
    let mut dir = dirs[0];
    let tip = p[5];
    let mut pos = Vec3::ZERO;
    let limit = c.max_joint_bend_deg.to_radians();
    for i in 0..5 {
        if i > 0 {
            let j = i - 1;
            // Filtre apériodique à pas fixe, sans retard sur la cible globale.
            let lag = if init { 0. } else { k * (-H / 0.018).exp() };
            let bend = turns[j].lerp(history[j], lag);
            history[j] = bend;
            let cap = limit.min(c.cone_rad[i]);
            let angle = bend.length();
            let knee = 0.75 * cap;
            let soft = knee + (cap - knee) * ((angle - knee) / (cap - knee)).tanh();
            let turn = if angle > knee {
                bend * (soft / angle)
            } else {
                bend
            };
            dir = Quat::from_scaled_axis(turn) * dir;
        }
        pos += LENGTHS_M[i] * (b.rotation * dir);
        p[i + 1] = pos;
    }
    // Une rotation commune conserve angles et longueurs, et réaligne la pointe.
    if let (Some(from), Some(to)) = (pos.try_normalize(), tip.try_normalize()) {
        let rotation = Quat::IDENTITY.slerp(Quat::from_rotation_arc(from, to), contact);
        for point in &mut p[1..] {
            *point = rotation * *point;
        }
    }
}

impl Solver {
    pub(super) fn constrain(&mut self, b: Input, p: &mut [Vec3; 6], advance: bool) {
        let c = &self.cfg;
        let a = b.channel_rotation * Vec3::X;
        let origin = b.entrance - b.base;
        let z = p.map(|q| (q - origin).dot(a));
        let (at, r, _) = section(p, z, c.capsule_radii_m);
        let offset = radial(at - origin, a);
        let fade = c.fade_m;
        let direct =
            smooth(z[5] / fade) * smooth((b.channel_radius_m + r - offset.length()) / fade);
        // La pose libre est reconstruite à chaque sous-pas. Une flexion sous
        // gravité peut sortir la section libre du rayon malgré une base alignée.
        // Capture progressive autour de l'axe visé, sans étirer les segments.
        let front = 0.030;
        let reach = LENGTHS_M.iter().sum::<f32>();
        let axis = b.rotation * Vec3::X;
        let aim = smooth((b.channel_radius_m - radial(origin, axis).length()) / fade)
            * smooth(origin.dot(axis) / front);
        // Estimer la portée sur la ligne de visée : la pointe libre sous
        // gravité peut être en retrait de plusieurs cm avant la projection.
        let aimed_depth = (reach * axis - origin).dot(a);
        let flare = (-aimed_depth).clamp(0., front);
        let capture = aim
            * smooth((reach + front - origin.length()) / fade)
            * smooth((aimed_depth + front) / fade)
            * smooth((b.channel_radius_m + r + 0.065 + flare - offset.length()) / fade);
        let contact = direct.max(capture);
        if contact > 0. {
            let free = *p;
            // Près de la limite de portée, répartir le recentrage sur la
            // chaîne entière par rotation commune, sans effacer sa courbure.
            let align = smooth((origin.length() + 0.045 - reach) / front) * capture;
            if align > 0. {
                let arc = Quat::from_rotation_arc(
                    p[5].try_normalize().unwrap_or(axis),
                    origin.normalize(),
                );
                let turn = Quat::IDENTITY.slerp(arc, align);
                for point in p.iter_mut().skip(1) {
                    *point = turn * *point;
                }
            }
            let alpha = c.compliance / (H * H);
            let mut lambda = [Vec3::ZERO; 6];
            // Hermite cubique, tangentes axiales aux deux bouts, puis axe droit.
            let start = (offset * (1. - align)).clamp_length_max((b.channel_radius_m - r).max(0.));

            let weights: [f32; 6] = std::array::from_fn(|i| {
                let remaining = LENGTHS_M[i..].iter().sum::<f32>();
                let ramp = fade.max(front);
                smooth((z[i] + 0.5 * (ramp - fade)) / ramp)
                    .max(smooth((aimed_depth - remaining + front) / ramp) * capture)
            });
            for _ in 0..12 {
                for i in 1..6 {
                    let u = weights[i];
                    if u == 0. {
                        continue;
                    }
                    let v = p[i] - origin;
                    let guide = start * (1. - smooth(v.dot(a) / (2. * fade)));
                    let target =
                        guide.clamp_length_max((b.channel_radius_m - c.capsule_radii_m[i]).max(0.));
                    let err = radial(v, a) - target;
                    let softness = alpha + (1. - u);
                    let dl = (-u * err - softness * lambda[i]) / (1. + alpha);
                    lambda[i] += dl;
                    p[i] += dl;
                }
                // XPBD, racine fixe et contraintes de distance de compliance nulle.
                for i in (0..5).rev() {
                    let delta = p[i + 1] - p[i];
                    let inv = if i == 0 { 0. } else { 1. };
                    let dl = (LENGTHS_M[i] - delta.length()) / (1. + inv);

                    let correction = dl * delta.normalize_or_zero();
                    p[i] -= inv * correction;
                    p[i + 1] += correction;
                }
            }
            // Reconstruction avant exacte, même après un nombre fini d'itérations.
            let projected = *p;
            for i in 0..5 {
                let segment = free[i + 1] - free[i];
                let dir = segment
                    .lerp(projected[i + 1] - projected[i], contact)
                    .try_normalize()
                    .unwrap_or(segment.normalize());
                p[i + 1] = p[i] + LENGTHS_M[i] * dir;
            }
        }
        fair_chain(p, b, c, &mut self.bends, contact, !advance);
        let z = p.map(|q| (q - origin).dot(a));
        let (_, r, tangent) = section(p, z, c.capsule_radii_m);
        let speed = if advance {
            (z[5] - self.metrics.depth_m) / H
        } else {
            0.
        };
        self.metrics = Metrics {
            depth_m: z[5],
            radius_m: r,
            incidence_rad: tangent.angle_between(a),
            axial_speed_m_s: speed,
            engagement: contact,
        };
        if advance {
            self.outputs.update(c, self.metrics, tangent.z - a.z);
        }
    }
}
impl ScalarOutputs {
    fn update(&mut self, c: &Config, m: Metrics, vertical: f32) {
        let e = m.engagement;
        let d = smooth(m.depth_m / c.depth_m);
        let r = (m.radius_m / c.radius_m).min(1.);
        let angle = smooth(m.incidence_rad / c.angle_rad);
        let speed = (m.axial_speed_m_s / c.speed_m_s).tanh();
        let open = r * (0.35 + 0.65 * d);
        let split = 0.25 * vertical.tanh();
        let k = &c.curves;
        let blend = 1. - (-H / c.response_s).exp();
        let filter = |out: &mut f32, x: f32, [gain, power]: [f32; 2]| {
            let goal = e * (gain * x.clamp(0., 1.).powf(power)).min(1.);
            *out = (*out + blend * (goal - *out)).clamp(0., 1.);
        };
        filter(&mut self.primary_open, open, k.primary_open);
        filter(
            &mut self.funnel_wrap,
            r * (1. - 0.45 * d) * (0.85 + 0.15 * speed),
            k.funnel_wrap,
        );
        filter(
            &mut self.pucker_seal,
            (1. - 0.65 * open) * (0.75 - 0.25 * speed),
            k.pucker_seal,
        );
        filter(&mut self.part_upper, open * (0.8 + split), k.part_upper);
        filter(&mut self.part_lower, open * (0.8 - split), k.part_lower);
        filter(
            &mut self.lateral_stretch,
            r * (0.25 + 0.75 * angle),
            k.lateral_stretch,
        );
        filter(
            &mut self.cheek_tension,
            d * r * (0.75 + 0.25 * angle),
            k.cheek_tension,
        );
        for i in 0..3 {
            filter(
                &mut self.secondary_retract[i],
                smooth((d - 0.15 * i as f32) / 0.7) * (0.9 + 0.1 * speed),
                k.secondary_retract[i],
            );
        }
    }
}
