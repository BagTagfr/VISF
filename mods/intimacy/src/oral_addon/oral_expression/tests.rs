use super::*;
use crate::math::joaat32;

const DT: f32 = 1. / 60.;

fn sample(e: f32, d: f32) -> Metrics {
    Metrics {
        engagement: e,
        depth_m: 0.12 * d,
        axial_speed_m_s: 0.35,
        ..Metrics::default()
    }
}

fn facial(p: Pose) -> [f32; 4] {
    let mut jaw = -0.75;
    let mut lid = -0.4;
    let mut squint = 0.2;
    let mut brow = 0.25;
    p.face(&mut jaw, -1.38, &mut lid, &mut squint, &mut brow);
    [jaw, lid, squint, brow]
}

#[test]
fn reset_is_exact_even_after_a_peak() {
    let mut c = Controller::default();
    let target = Some(Vec3::new(1., 1., 1.));
    for e in [0., -0.1, f32::NAN] {
        for _ in 0..60 {
            c.step(sample(1., 1.), target, DT);
        }
        let p = c.step(sample(e, 1.), target, DT);
        assert_eq!(p, Pose::default());
        assert_eq!(facial(p), [-0.75, -0.4, 0.2, 0.25]);
        assert_eq!(p.fallback(0.7), 0.7);
        let q = Quat::new(0.1, 0., 0., 0.99);
        assert_eq!(p.local(joaat32("SKEL_Neck1"), q, Vec3::ONE), (q, Vec3::ONE));
        assert_eq!(c.step(sample(1., 1.), target, DT),
                   Controller::default().step(sample(1., 1.), target, DT));
    }
}

#[test]
fn target_is_head_relative_and_bounded() {
    let cfg = Config::default();
    let rot = Quat::from_axis_angle(Vec3::new(0., 0., 1.), 1.2);
    let origin = Vec3::new(5., 8., 2.);
    let mouth = origin.add(rot.rotate_vec(Vec3::new(-0.022, 0.088, 0.)));
    let local = partner_local(Vec3::new(0., 1., 0.), origin, 1.2, mouth, rot);
    assert!(angles(Some(local), cfg).iter().all(|a| a.abs() < 0.001));
    for sign in [-1., 1.] {
        let v = Vec3::new(10. * sign, 0.01, sign);
        assert_eq!(angles(Some(v), cfg), [sign * cfg.yaw_deg, sign * cfg.pitch_deg]);
    }
    for v in [None, Some(Vec3::ZERO), Some(Vec3::new(0., -1., 0.)), Some(Vec3::new(f32::NAN, 1., 0.))] {
        assert_eq!(angles(v, cfg), [0.; 2]);
    }
}

#[test]
fn saturated_input_preserves_jaw_lids_and_neck_limits() {
    let mut c = Controller::default();
    for i in 0..180 {
        let side = if i < 90 { 1. } else { -1. };
        let p = c.step(sample(2., 4.), Some(Vec3::new(1., 0.1, side)), DT);
        let [jaw, lid, squint, brow] = facial(p);
        assert!((-1.38..=-0.75).contains(&jaw));
        assert!((-1.0..=-0.4).contains(&lid));
        assert!((0.2..=1.).contains(&squint) && (0.25..=1.).contains(&brow));
        assert!(p.neck_yaw.hypot(p.neck_pitch) <= c.config.neck_deg + 1e-5);
        assert!(p.fallback(0.95) * 28. <= 28.);
        assert!(p.chest.abs() <= c.config.chest_m && p.shoulder.abs() <= c.config.shoulder_m);
        if i > 60 {
            assert!(jaw < -0.84 && lid < -0.85 && brow > 0.35);
        }
    }
}

#[test]
fn speed_intensifies_squint_and_closure_reduces_tracking() {
    let settle = |depth, speed| {
        let mut c = Controller::default();
        let mut m = sample(1., depth);
        m.axial_speed_m_s = speed;
        let mut p = Pose::default();
        for _ in 0..120 {
            p = c.step(m, Some(Vec3::new(0., 1., 0.25)), DT);
        }
        p
    };
    let shallow = settle(0.2, 0.);
    let slow = settle(1., 0.);
    let fast = settle(1., -0.35);
    assert!(shallow.jaw < slow.jaw && slow.squint < fast.squint);
    assert!(shallow.neck_yaw > slow.neck_yaw && slow.neck_yaw > fast.neck_yaw);
    assert!(fast.neck_yaw > 0.);
}

#[test]
fn continuous_entry_peak_and_exit() {
    for fps in [30, 60, 120] {
        let mut c = Controller::default();
        let mut prev = Pose::default();
        let dt = 1. / fps as f32;
        for i in 0..=4 * fps {
            let t = i as f32 * dt;
            let e = t.min(4. - t).clamp(0., 1.);
            let d = 0.5 - 0.5 * (t * std::f32::consts::FRAC_PI_2).cos();
            let p = c.step(sample(e, d), Some(Vec3::new(0.3, 1., t.sin())), dt);
            for (a, b) in facial(p).into_iter().zip(facial(prev)) {
                assert!(a.is_finite() && (a - b).abs() < 2. * dt);
            }
            assert!((p.neck_yaw - prev.neck_yaw).hypot(p.neck_pitch - prev.neck_pitch) < 12. * dt);
            assert!((p.chest - prev.chest).abs() < 0.02 * dt);
            assert!((p.shoulder - prev.shoulder).abs() < 0.02 * dt);
            prev = p;
        }
        assert_eq!(prev, Pose::default());
    }
}

#[test]
fn only_known_secondary_tracks_are_changed() {
    let p = Pose { chest: 0.002, shoulder: 0.003, neck_pitch: 1., ..Pose::default() };
    let local = |s| p.local(joaat32(s), Quat::IDENTITY, Vec3::ZERO);
    for name in ["SKEL_Spine5", "SKEL_Spine6"] {
        assert_eq!(local(name).1, Vec3::new(0., 0.001, 0.));
    }
    for name in ["SKEL_L_Clavicle", "SKEL_R_Clavicle"] {
        assert_eq!(local(name).1, Vec3::new(0.003, 0., 0.));
    }
    for name in ["SKEL_Neck0", "SKEL_Neck1", "SKEL_Neck2"] {
        assert_ne!(local(name).0, Quat::IDENTITY);
    }
    for name in ["SKEL_Head", "SKEL_ROOT", "FB_Jaw"] {
        assert_eq!(local(name), (Quat::IDENTITY, Vec3::ZERO));
    }
}

#[test]
fn live_tuning_changes_face_and_breath_without_restarting_the_scene() {
    let mut layer = Controller::default();
    let mut reference = Controller::default();
    let m = sample(1., 1.);
    for _ in 0..60 {
        layer.step(m, None, DT);
        reference.step(m, None, DT);
    }
    let cfg: Config = toml::from_str(
        "jaw_gain = 0.09\nlid = 0.42\nsquint = 0.12\nchest_m = 0.005\nshoulder_m = 0.006",
    ).unwrap();
    assert!(cfg.valid());
    layer.configure(cfg);
    let next = layer.step(m, None, DT);
    let base = reference.step(m, None, DT);
    assert!(base.chest.abs() > 0.0001);
    assert_eq!(next.jaw, base.jaw * 0.5);
    assert_eq!(next.lid, base.lid * 0.5);
    assert_eq!(next.squint, base.squint * 0.5);
    assert_eq!(next.chest, base.chest * 2.);
    assert_eq!(next.shoulder, base.shoulder * 2.);
}

#[test]
fn config_defaults_disable_and_reject_invalid_values() {
    let cfg: Config = toml::from_str("enabled = false").unwrap();
    assert!(cfg.valid());
    assert_eq!(Controller::new(cfg).step(sample(1., 1.), None, DT), Pose::default());
    for text in ["yaw_deg = 31.0", "neck_deg = nan", "depth_m = 0.0", "face_rate = inf"] {
        assert!(!toml::from_str::<Config>(text).unwrap().valid());
    }
}
