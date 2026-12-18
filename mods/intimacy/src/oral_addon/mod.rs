//! Read-only telemetry. No mutable host references or addresses leave the callbacks.
use crate::math::{Quat, Vec3};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicBool, Ordering::*},
    },
    time::{Duration, Instant},
};
#[allow(dead_code)] // API lue par `skeleton.rs` / `face.rs`, pas encore câblée partout.
pub(crate) mod chain_ik;
pub(crate) mod oral_expression;
mod sample;
use sample::*;
#[cfg(test)]
mod tests;

const WINDOW: Duration = Duration::from_secs(10);
const CAP: usize = 32768;
static DEST: OnceLock<PathBuf> = OnceLock::new();
static LIVE: AtomicBool = AtomicBool::new(false);
static SESSION: Mutex<Option<Capture>> = Mutex::new(None);
#[derive(Deserialize)]
struct Config {
    schema: u32,
    enabled: bool,
    probe_only: bool,
}
fn allowed(text: &str) -> bool {
    matches!(
        toml::from_str::<Config>(text),
        Ok(Config {
            schema: 1,
            enabled: true,
            probe_only: true
        })
    )
}
pub(crate) fn init() {
    chain_ik::init();
    // Fixed at build time. Never use host working directory, game or user environment.
    let Some(dir) = option_env!("VISF_PROBE_INSTANCE_DIR")
        .map(Path::new)
        .or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2)) else {
        return;
    };
    let Ok(text) = fs::read_to_string(dir.join("config.toml")) else {
        return;
    };
    if allowed(&text) {
        let _ = DEST.set(dir.join("oral_probe.json"));
    }
}
pub(crate) fn active() -> bool {
    LIVE.load(Acquire)
}
pub(crate) fn stage(eligible: bool) {
    let Some(dest) = DEST.get() else { return };
    LIVE.store(false, Release);
    if let Ok(mut guard) = SESSION.lock() {
        *guard = None;
        if eligible && matches!(dest.try_exists(), Ok(false)) {
            *guard = Some(Capture::new());
            LIVE.store(true, Release);
        }
    }
}

#[derive(Default, Serialize, Clone, Copy)]
struct Range {
    n: u64,
    min: f32,
    max: f32,
}
impl Range {
    fn add(&mut self, v: f32) {
        if !v.is_finite() {
            return;
        }
        if self.n == 0 {
            self.min = v;
            self.max = v;
        }
        self.min = self.min.min(v);
        self.max = self.max.max(v);
        self.n += 1;
    }
}
#[derive(Default, Clone, Copy)]
struct Channel {
    id: u32,
    format: u8,
    values: Range,
}
#[derive(Serialize)]
struct Record<T> {
    time_s: f64,
    value: T,
}
struct Capture {
    origin: Option<Instant>,
    pending: Option<(Instant, Mouth)>,
    rig: Option<[i32; 6]>,
    times: [Vec<f64>; 2],
    channels: [[Channel; 45]; 2],
    lengths: Vec<Record<[f32; 5]>>,
    mouths: Vec<Record<Mouth>>,
    overflow: bool,
}
impl Capture {
    fn new() -> Self {
        Self {
            origin: None,
            pending: None,
            rig: None,
            times: std::array::from_fn(|_| Vec::with_capacity(CAP)),
            channels: [[Channel::default(); 45]; 2],
            lengths: Vec::with_capacity(CAP),
            mouths: Vec::with_capacity(CAP),
            overflow: false,
        }
    }
    fn reset(&mut self) {
        self.origin = None;
        self.pending = None;
        self.rig = None;
        for ts in &mut self.times {
            ts.clear()
        }
        self.channels = [[Channel::default(); 45]; 2];
        self.mouths.clear();
        self.lengths.clear();
        self.overflow = false;
    }
    fn mouth(&mut self, now: Instant, m: Mouth) {
        self.pending = Some((now, m));
        if let Some(t) = self.origin {
            if self.mouths.len() < CAP {
                self.mouths.push(Record {
                    time_s: now.duration_since(t).as_secs_f64(),
                    value: m,
                });
            } else {
                self.overflow = true
            }
        }
    }
    fn chain(&mut self, now: Instant, input: Option<([i32; 6], [f32; 5])>) {
        let Some((ids, lengths)) = input else {
            self.reset();
            return;
        };
        if self.rig.is_some_and(|r| r != ids) {
            self.reset();
            return;
        }
        if self.origin.is_none() {
            let Some((stamp, _)) = self.pending else {
                return;
            };
            if now.duration_since(stamp) >= WINDOW {
                return;
            }
            self.origin = Some(now);
            self.rig = Some(ids);
        }
        if self.lengths.len() < CAP {
            self.lengths.push(Record {
                time_s: now.duration_since(self.origin.unwrap()).as_secs_f64(),
                value: lengths,
            });
        } else {
            self.overflow = true
        }
    }
    fn pose(&mut self, now: Instant, i: usize) {
        if let Some(t) = self.origin {
            if self.times[i].len() < CAP {
                self.times[i].push(now.duration_since(t).as_secs_f64());
            } else {
                self.overflow = true
            }
        }
    }
    fn done(&self, now: Instant) -> bool {
        self.origin.is_some_and(|t| now.duration_since(t) >= WINDOW)
    }
    fn report(&self) -> serde_json::Value {
        use serde_json::json;
        let actors:Vec<_>=(0..2).map(|i|{
    let times=&self.times[i];
    let dt:Vec<_>=times.windows(2).map(|t| t[1]-t[0]).collect();
    let span=dt.iter().sum::<f64>();
    let hz=(span>0.).then(||dt.len() as f64/span);
    let channels:Vec<_>=self.channels[i].iter().enumerate().filter(|(_,c)| c.values.n>0).map(|(index,c)|{
        json!({"id":format!("0x{:08X}",c.id),"name":NAMES[index],"format":c.format,
          "track":if index<2{"GenericControl"}else{"FacialTranslation"},"range":c.values})
    }).collect();
    json!({"actor":i,"pose_calls":times.len(),"observed_hz":hz,"dt_s":dt,"first_pose_s":times.first(),"channels":channels})
  }).collect();
        let complete = !self.overflow
            && self.lengths.len() > 1
            && self.mouths.len() > 1
            && self.mouths.iter().any(|m| m.value.jaw_local.is_some())
            && self.times.iter().all(|v| v.len() > 1)
            && self
                .channels
                .iter()
                .all(|a| a[2..].iter().any(|c| c.values.n > 0));
        json!({"schema":1,"window_s":WINDOW.as_secs(),"complete":complete,"overflow":self.overflow,
    "source":"VISF 0.1.10-wip / stock commands after clamp, before native evaluation",
    "units":"VISF object units, seconds, xyzw","chain_order":["Base","01","02","03","Head","Tip"],
    "segment_lengths":self.lengths,"mouth":self.mouths,"actors":actors})
    }
}

fn save(path: &Path, c: &Capture) -> io::Result<()> {
    let bytes = serde_json::to_vec_pretty(&c.report())?;
    let mut f = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(path)?;
    f.write_all(&bytes)?;
    f.sync_all()
}
fn event(f: impl FnOnce(&mut Capture, Instant)) {
    if !active() {
        return;
    }
    let Ok(mut guard) = SESSION.lock() else {
        return;
    };
    let Some(c) = guard.as_mut() else { return };
    let now = Instant::now();
    if !c.done(now) {
        f(c, now);
        return;
    }
    LIVE.store(false, Release);
    let Some(finished) = guard.take() else { return };
    drop(guard);
    if let Some(dest) = DEST.get() {
        let _ = std::thread::Builder::new()
            .name("visf-probe-json".into())
            .spawn(move || {
                if let Err(e) = save(dest, &finished) {
                    tracing::warn!("oral probe: {e}")
                }
            });
    }
}

pub(crate) fn pose(i: usize) {
    event(|c, t| c.pose(t, i))
}
pub(crate) unsafe fn chain(skel: usize, ids: impl ExactSizeIterator<Item = i32>) {
    let input = unsafe { sample::read_chain(skel, ids) };
    event(|c, t| c.chain(t, input))
}
pub(crate) unsafe fn mouth(
    skel: usize,
    jaw: Option<i32>,
    hq: Quat,
    ht: Vec3,
    obj: Vec3,
    world: Vec3,
) {
    if let Some(m) = unsafe { sample::read_mouth(skel, jaw, hq, ht, obj, world) } {
        event(|c, t| c.mouth(t, m))
    }
}
pub(crate) fn face(
    i: usize,
    controls: &[u32],
    jaw: u32,
    y: f32,
    primary: &[(u32, f32); 33],
    extra: &[(u32, f32); 8],
    lookup: impl Fn(bool, u32) -> Option<u8>,
) {
    let mut batch = [None; 45];
    for (index, (id, v)) in controls
        .iter()
        .copied()
        .map(|id| (id, 1.))
        .chain([(jaw, y)])
        .chain(primary.iter().chain(extra).copied())
        .enumerate()
    {
        if let Some(fmt @ (3 | 4)) = lookup(index < 2, id) {
            batch[index] = Some((id, fmt, v.clamp(-1., 1.)));
            if index == 2 && fmt == 3 {
                batch[44] = Some((id, fmt, 0.));
            }
        }
    }
    event(|c, _| {
        if c.origin.is_some() {
            record(&mut c.channels[i], batch)
        }
    })
}
fn record(out: &mut [Channel; 45], batch: [Option<(u32, u8, f32)>; 45]) {
    for (slot, item) in out.iter_mut().zip(batch) {
        if let Some((id, format, v)) = item {
            slot.id = id;
            slot.format = format;
            slot.values.add(v)
        }
    }
}
const NAMES: [&str; 45] = [
    "enable",
    "enable",
    "jaw_y",
    "eye_lid",
    "eye_lid",
    "eye_squint",
    "eye_squint",
    "brow_inner",
    "brow_inner",
    "brow_furrow",
    "brow_furrow",
    "cheek_lift",
    "cheek_lift",
    "nose_tension",
    "nose_tension",
    "lip_funnel",
    "lip_funnel",
    "lip_funnel",
    "lip_funnel",
    "lip_push",
    "lip_push",
    "lip_push",
    "lip_push",
    "lip_pucker",
    "lip_pucker",
    "lip_pucker",
    "lip_pucker",
    "lip_smile",
    "lip_smile",
    "mouth_stretch_l",
    "mouth_stretch_r",
    "upper_lip_part",
    "upper_lip_part",
    "lower_lip_part",
    "lower_lip_part",
    "mouth_shape_a",
    "mouth_shape_b",
    "lip_bite",
    "lip_bite",
    "lip_bite",
    "lip_seal",
    "lip_seal",
    "lip_seal",
    "lip_seal",
    "jaw_x",
];
