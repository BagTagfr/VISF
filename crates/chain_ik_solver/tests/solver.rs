use chain_ik_solver::*;
fn weights(s: &Solver) -> [f32; 10] {
    let o = s.cached_outputs();
    let [a, b, c] = o.secondary_retract;
    [
        o.primary_open,
        o.funnel_wrap,
        o.pucker_seal,
        o.part_upper,
        o.part_lower,
        o.lateral_stretch,
        o.cheek_tension,
        a,
        b,
        c,
    ]
}
fn check(s: &Solver) {
    let p = s.transforms().unwrap();
    for i in 0..6 {
        let q = Quat::from_array(p[i].rot);
        assert!((q.length() - 1.).abs() < 1e-5);
        if i < 5 {
            let segment = Vec3::from_array(p[i + 1].pos) - Vec3::from_array(p[i].pos);
            assert!((segment.length() / LENGTHS_M[i] - 1.).abs() < 0.001);
            assert!((segment.normalize() - q * Vec3::X).length() < 0.0001);
        }
    }
    let m = s.metrics();
    assert!([
        m.depth_m,
        m.radius_m,
        m.incidence_rad,
        m.axial_speed_m_s,
        m.engagement
    ]
    .iter()
    .all(|v| v.is_finite()));
    assert!(weights(s).iter().all(|v| (0.0..=1.0).contains(v)));
}
fn level() -> Solver {
    let mut s = Solver::default();
    s.configure(&DEFAULT_CONFIG.replace("gravity = 9.81", "gravity = 0.0"))
        .unwrap();
    s
}
#[test]
fn layout() {
    assert_eq!(std::mem::size_of::<Transform48>(), 32);
    assert_eq!(std::mem::offset_of!(Transform48, pos), 16);
    assert_eq!(std::mem::offset_of!(Transform48, scale), 28);
}
#[test]
fn jitter_and_clamp() {
    let mut s = Solver::default();
    let mut seed = 57u32;
    s.step(0.07005, Input::default());
    assert_eq!(s.ticks(), 12);
    let mut time = 0.;
    for _ in 0..3000 {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let dt = 0.015 + 0.055 * seed as f32 / u32::MAX as f32;
        time += dt;
        let b = Input {
            base: Vec3::Y * 0.02 * time.cos(),
            rotation: Quat::from_rotation_y(0.2 * time.sin()),
            entrance: Vec3::X * (0.14 + 0.07 * time.sin()),
            channel_rotation: Quat::from_rotation_z(0.1 * time.cos()),
            linear_accel: Vec3::Y * 15. * time.cos(),
            angular_accel: Vec3::Z * 50. * time.sin(),
            ..Input::default()
        };
        s.step(dt, b);
        check(&s);
    }
}
fn run(n: u32, moving: bool) -> Solver {
    let mut s = Solver::default();
    for j in 0..=n {
        let x = if moving {
            0.20 - 0.1 * j as f32 / n as f32
        } else {
            0.11
        };
        let b = Input {
            entrance: Vec3::X * x,
            rotation: Quat::from_rotation_z(0.06),
            ..Input::default()
        };
        s.step(if j == 0 { 0. } else { 10. / n as f32 }, b);
    }
    assert_eq!(s.ticks(), 2400);
    check(&s);
    s
}
#[test]
fn exact_rates_and_pure_cache() {
    let s = run(267, false);
    assert!(s.cached_outputs().primary_open > 0.);
    for n in [250, 600, 1440] {
        let other = run(n, false);
        assert_eq!(s.transforms(), other.transforms());
        assert_eq!(s.metrics(), other.metrics());
        for _ in 0..12000 {
            assert_eq!(s.cached_outputs(), other.cached_outputs());
        }
    }
}
#[test]
fn translating_channel() {
    let s = run(267, true);
    for n in [250, 600, 1440] {
        let other = run(n, true);
        for (a, b) in s
            .transforms()
            .unwrap()
            .iter()
            .zip(other.transforms().unwrap())
        {
            assert!(Vec3::from(a.pos).distance(Vec3::from(b.pos)) < 1e-5);
        }
        for (a, b) in weights(&s).into_iter().zip(weights(&other)) {
            assert!((a - b).abs() < 0.0001);
        }
    }
}
#[test]
fn smooth_round_trip() {
    let mut s = level();
    let mut last = [0.; 10];
    let mut prev = Vec3::X * LENGTHS_M.iter().sum::<f32>();
    let mut peak = 0f32;
    // Parcourir aussi les 30 mm de capture avant de vérifier le retour à zéro.
    for j in (0..=620).chain((0..620).rev()) {
        let b = Input {
            entrance: Vec3::new(0.24 - j as f32 * 0.00025, 0.012, 0.),
            ..Input::default()
        };
        s.step(1. / 240., b);
        check(&s);
        let tip = Vec3::from(s.transforms().unwrap()[5].pos);
        assert!(prev.distance(tip) < 0.001, "{j} {prev} {tip}");
        prev = tip;
        peak = peak.max(tip.y);
        for (a, b) in weights(&s).into_iter().zip(last) {
            assert!((a - b).abs() < 0.04);
        }
        last = weights(&s);
    }
    assert!(peak > 0.009);
    assert!(last.iter().all(|v| *v < 1e-4));
}
#[test]
fn reset() {
    let mut s = Solver::default();
    let b = Input {
        entrance: Vec3::X * 0.1,
        ..Input::default()
    };
    s.step(0.03723, b);
    assert!(weights(&s)[0] > 0.);
    for valid in [[false; 6], [true, true, false, true, true, true]] {
        s.step(0.04, Input { valid, ..b });
        assert!(s.transforms().is_none());
        assert_eq!(weights(&s), [0.; 10]);
        s.step(0.03723, b);
        let mut fresh = Solver::default();
        fresh.step(0.03723, b);
        assert_eq!(s.transforms(), fresh.transforms());
        assert_eq!(weights(&s), weights(&fresh));
    }
    s.step(f32::NAN, b);
    check(&s);
    s.step(
        0.01,
        Input {
            base: Vec3::NAN,
            ..b
        },
    );
    assert!(s.transforms().is_none());
}
#[test]
fn reload_and_section() {
    let mut s = level();
    let b = Input {
        entrance: Vec3::X * (LENGTHS_M.iter().sum::<f32>() - LENGTHS_M[4] * 0.5),
        ..Input::default()
    };
    s.step(0., b);
    assert!((s.metrics().radius_m - 0.0175).abs() < 1e-6);
    let cfg = DEFAULT_CONFIG.replace("0.016]", "0.018]");
    s.configure(&cfg).unwrap();
    assert!(s.configure(&cfg.replace("0.018]", "nan]")).is_err());
    assert_eq!(s.capsule_radii_m()[5], 0.018);
    s.reload("config.toml").unwrap();
    assert_eq!(s.capsule_radii_m()[5], 0.016);
}
#[test]
fn free_response_and_cones() {
    let mut s = Solver::default();
    let mut driven = level();
    for _ in 0..100 {
        s.step(0.04, Input::default());
        driven.step(
            0.04,
            Input {
                linear_accel: Vec3::Y * 12.,
                angular_accel: Vec3::Z * 80.,
                ..Input::default()
            },
        );
    }
    assert!(s.transforms().unwrap()[5].pos[2] < -0.001);
    assert!(driven.transforms().unwrap()[5].pos[1] < -0.001);
    let mut prev = Vec3::X;
    for (joint, limit) in driven
        .transforms()
        .unwrap()
        .iter()
        .zip([0.24, 0.45, 0.48, 0.22, 0.38])
    {
        let dir = Quat::from_array(joint.rot) * Vec3::X;
        assert!(dir.angle_between(prev) <= limit + 1e-5);
        prev = dir;
    }
}
#[test]
fn projected_depth_and_speed() {
    let mut s = level();
    let mut b = Input {
        entrance: Vec3::new(0.12, 0.012, 0.),
        ..Input::default()
    };
    s.step(0., b);
    let d = s.metrics().depth_m;
    b.entrance.x -= 0.001;
    s.step(1. / 240., b);
    let measured = s.transforms().unwrap()[5].pos[0] - b.entrance.x;
    assert!((s.metrics().depth_m - measured).abs() < 1e-6);
    assert!((s.metrics().axial_speed_m_s - (measured - d) * 240.).abs() < 1e-5);
}
