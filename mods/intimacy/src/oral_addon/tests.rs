use super::*;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

struct Fixture {
    skel: Vec<u8>,
    buf: Vec<u8>,
}
impl Fixture {
    fn new() -> Self {
        let mut skel = vec![0u8; 0x200];
        let mut buf = vec![0u8; 0x400];
        skel[..8].copy_from_slice(&(buf.as_ptr() as usize).to_ne_bytes());
        skel[0x1d4..0x1d8].copy_from_slice(&6i32.to_ne_bytes());
        skel[0x1d8..0x1dc].copy_from_slice(&6i32.to_ne_bytes());
        for id in 0..6 {
            let off = 6 * 0x60 + 0x30 + id * 2;
            buf[off..off + 2].copy_from_slice(&(id as i16).to_ne_bytes());
            for block in [0, 7 * 0x30] {
                let p = block + id * 0x30;
                buf[p + 12..p + 16].copy_from_slice(&1f32.to_ne_bytes());
                buf[p + 16..p + 20].copy_from_slice(&((id * (id + 1) / 2) as f32).to_ne_bytes());
            }
        }
        Self { skel, buf }
    }
    fn ptr(&self) -> usize {
        self.skel.as_ptr() as usize
    }
    fn mouth(&self) -> Mouth {
        unsafe {
            sample::read_mouth(
                self.ptr(),
                Some(1),
                Quat::IDENTITY,
                Vec3::ONE,
                Vec3::ONE,
                Vec3::ZERO,
            )
        }
        .unwrap()
    }
}

#[test]
fn config_fails_closed() {
    let raw = include_str!("../../../../config.toml");
    let enabled = raw.replacen("enabled = false", "enabled = true", 1);
    assert!(allowed(&enabled));
    assert!(!allowed(&enabled.replacen(
        "probe_only = true",
        "probe_only = false",
        1
    )));
    assert!(!allowed("enabled = true"));
    assert!(!allowed("schema=1\nenabled=false\nprobe_only=true"));
}

#[test]
fn live_profile_boots_chain_ik_despite_probe_gate() {
    let raw = include_str!("../../../../config.toml");
    let live = raw
        .replacen("enabled = false", "enabled = true", 1)
        .replacen("probe_only = true", "probe_only = false", 1);
    // La capture JSON (`allowed`) refuse ce profil...
    assert!(!allowed(&live));
    // ... mais `init()` appelle `chain_ik::init()` avant ce filtre : le démarrage réel sur
    // le même `config.toml` arme le solveur, donc hot-reload et chaîne IK tournent en jeu.
    let dir = std::env::temp_dir().join(format!(
        "chain-ik-boot-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("config.toml"), &live).unwrap();
    assert!(
        chain_ik::boot_for_test(&dir),
        "config live doit armer le solveur"
    );
    assert!(chain_ik::armed());
    assert!(!chain_ik::valid(), "aucun pas de solveur avant la première pose");
    chain_ik::reset();
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn remap_readonly_and_delayed() {
    let mut f = Fixture::new();
    let snapshot = f.buf.clone();
    let now = Instant::now();
    let mut c = Capture::new();
    c.mouth(now, f.mouth());
    for n in 0..6 {
        c.chain(now, unsafe { sample::read_chain(f.ptr(), 0..n) });
        assert!(c.origin.is_none());
    }
    c.mouth(now, f.mouth());
    let six = unsafe { sample::read_chain(f.ptr(), 0..6) }.unwrap();
    assert_eq!(six.1, [1., 2., 3., 4., 5.]);
    c.chain(now, Some(six));
    assert!(!c.done(now + Duration::from_millis(9999)));
    assert!(c.done(now + WINDOW));
    c.mouth(now, f.mouth());
    assert_eq!(
        c.report()["mouth"][0]["value"]["target_head"],
        serde_json::json!([0., 0., 0.])
    );
    assert_eq!(f.buf, snapshot);
    f.buf[6 * 0x60 + 0x30] = 255;
    c.chain(now, unsafe { sample::read_chain(f.ptr(), 0..6) });
    assert!(c.origin.is_none() && c.lengths.is_empty());
}

#[test]
fn synthetic_timing_ranges_and_no_overwrite() {
    let f = Fixture::new();
    let mut c = Capture::new();
    let now = Instant::now();
    c.mouth(now, f.mouth());
    for k in 0..1000 {
        let t = now + Duration::from_millis(k * 10);
        c.chain(t, unsafe { sample::read_chain(f.ptr(), 0..6) });
        c.mouth(t, f.mouth());
        for i in 0..2 {
            c.pose(t, i);
            let mut batch = [None; 45];
            batch[2] = Some((0xFFA72C3E, 3, -((k % 2) as f32)));
            record(&mut c.channels[i], batch);
        }
    }
    let file = std::env::temp_dir().join(format!(
        "synthetic-{}-{}.json",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    save(&file, &c).unwrap();
    assert_eq!(
        save(&file, &c).unwrap_err().kind(),
        io::ErrorKind::AlreadyExists
    );
    let data: serde_json::Value = serde_json::from_slice(&fs::read(file).unwrap()).unwrap();
    assert_eq!(data["complete"], true);
    let actor = &data["actors"][0];
    assert!((actor["observed_hz"].as_f64().unwrap() - 100.).abs() < 1e-6);
    assert_eq!(actor["dt_s"].as_array().unwrap().len(), 999);
    assert_eq!(actor["channels"][0]["range"]["min"], -1.);
    assert_eq!(actor["channels"][0]["range"]["max"], 0.);
}

#[test]
fn real_clock_synthetic_callbacks() {
    let path = std::env::temp_dir().join(format!(
        "test-clock-{}-{}.json",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    DEST.set(path.clone()).unwrap();
    stage(false);
    assert!(!active());
    stage(true);
    let f = Fixture::new();
    let snapshot = f.buf.clone();
    let start = Instant::now();
    while active() {
        assert!(start.elapsed() < Duration::from_secs(15));
        unsafe {
            mouth(
                f.ptr(),
                Some(1),
                Quat::IDENTITY,
                Vec3::ONE,
                Vec3::ONE,
                Vec3::ZERO,
            );
            chain(f.ptr(), 0..6);
        }
        for i in 0..2 {
            pose(i);
            face(
                i,
                &[1, 2],
                0xFFA72C3E,
                -2.,
                &[(4, 0.); 33],
                &[(5, 0.); 8],
                |_, id| match id {
                    4 => Some(4),
                    5 => None,
                    _ => Some(3),
                },
            );
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    assert!(start.elapsed() >= WINDOW);
    let data: serde_json::Value = loop {
        if let Ok(bytes) = fs::read(&path) {
            if let Ok(j) = serde_json::from_slice(&bytes) {
                break j;
            }
        }
        assert!(start.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(50));
    };
    assert_eq!(data["complete"], true);
    assert_eq!(data["actors"][0]["channels"].as_array().unwrap().len(), 37);
    assert_eq!(data["actors"][0]["channels"][2]["range"]["min"], -1.);
    assert_eq!(f.buf, snapshot);
    stage(true);
    assert!(!active());
}
