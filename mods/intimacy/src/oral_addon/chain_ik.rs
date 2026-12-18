//! Chaîne IK orale : état entièrement local, aucune référence hôte ne sort du module.
//!
//! - Dossier d'instance, par priorité : `VISF_PROBE_INSTANCE_DIR` runtime, dossier réel de
//!   `bbc_mods.dll` s'il contient un `config.toml`, puis `option_env!` / `CARGO_MANIFEST_DIR`.
//! - Activation : `schema == 1 && enabled && !probe_only`. Sinon le solveur ne fait aucun pas.
//! - `config.toml` est relu en tâche de fond dès que son `mtime` bouge (~500 ms). Une relecture
//!   invalide est ignorée en silence : la dernière configuration valide reste en vigueur.
//! - Le solveur et ses caches vivent derrière un `Mutex` ; `skeleton.rs` appelle [`step`] une
//!   seule fois par tick de pose, `face.rs` ne lit que des `AtomicU32` (bits `f32`), sans verrou.

use super::oral_expression;
use chain_ik_solver::{Input, Quat, ScalarOutputs, Solver, Transform48, Vec3};
use serde::Deserialize;
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicU32, Ordering::*},
    },
    time::{Duration, Instant, SystemTime},
};

/// Cadence de surveillance du `mtime` de `config.toml`.
const POLL: Duration = Duration::from_millis(500);
/// Une ligne de diagnostic toutes les 30 frames résolues.
const LOG_EVERY: u64 = 30;
/// Au-delà, le journal local est tronqué plutôt que de grossir indéfiniment.
const LOG_MAX_BYTES: u64 = 1 << 20;
/// Poids scalaires publiés, dans l'ordre de `ScalarOutputs`.
const WEIGHTS: usize = 10;
/// Plages `[chain_ik.face]` publiées, dans l'ordre de `FaceRanges::slots`.
const RANGES: usize = 15;
/// Bornes des accélérations estimées : une téléportation ne doit pas saturer le solveur.
const ACCEL_MAX: f32 = 250.;
/// Lissage des accélérations : le bruit d'échantillonnage ne doit pas secouer les ressorts.
const SMOOTH: f32 = 0.35;

static WEIGHT_ATOMS: [AtomicU32; WEIGHTS] = [const { AtomicU32::new(0) }; WEIGHTS];
static RANGE_ATOMS: [AtomicU32; RANGES] = [const { AtomicU32::new(0) }; RANGES];
/// `1.0` dès qu'une pose complète est résolue, `0.0` sinon (fail-closed).
static VALID: AtomicU32 = AtomicU32::new(0);
/// `1.0` seulement si `schema == 1 && enabled && !probe_only`.
static ARMED: AtomicU32 = AtomicU32::new(0);
/// Poids d'alignement de la base résolue vers la bouche (`[chain_ik].base_aim_weight`).
static BASE_AIM_WEIGHT: AtomicU32 = AtomicU32::new(0x3F80_0000);
/// Acteur cible pour `face.rs`, `u32::MAX` si aucun.
static ACTOR: AtomicU32 = AtomicU32::new(u32::MAX);
static STATE: Mutex<Option<ChainState>> = Mutex::new(None);

fn put(slot: &AtomicU32, value: f32) {
    slot.store(value.to_bits(), Release)
}

fn get(slot: &AtomicU32) -> f32 {
    f32::from_bits(slot.load(Acquire))
}

/// Conversion depuis `crate::math` : le solveur ne voit que ses propres types.
pub(crate) fn vec3(v: crate::math::Vec3) -> Vec3 {
    Vec3::new(v.x, v.y, v.z)
}

pub(crate) fn quat(q: crate::math::Quat) -> Quat {
    Quat::from_xyzw(q.x, q.y, q.z, q.w)
}

/// Entrée d'un tick de pose, déjà exprimée dans le repère monde translaté à la base du pénis.
pub(crate) struct Frame {
    pub actor: usize,
    pub partner_local: Option<crate::math::Vec3>,
    pub base: Vec3,
    pub rotation: Quat,
    pub entrance: Vec3,
    pub channel_rotation: Quat,
    /// Os de la chaîne effectivement résolus cette frame (statut `6/6` du journal).
    pub bones: u8,
}

/// Les 10 poids scalaires, nommés.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Weights {
    pub primary_open: f32,
    pub funnel_wrap: f32,
    pub pucker_seal: f32,
    pub part_upper: f32,
    pub part_lower: f32,
    pub lateral_stretch: f32,
    pub cheek_tension: f32,
    pub secondary_retract: [f32; 3],
}

/// Plages `[chain_ik.face]` : un poids `[0, 1]` est remappé dans la plage configurée.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FaceRanges {
    pub jaw_y_closed: f32,
    pub jaw_y_open: f32,
    pub lip_funnel: [f32; 2],
    pub lip_pucker: [f32; 2],
    pub upper_lip_part: [f32; 2],
    pub lower_lip_part: [f32; 2],
    pub mouth_stretch: [f32; 2],
    pub cheek_lift: [f32; 2],
    pub lip_push: f32,
}

impl FaceRanges {
    const fn slots(self) -> [f32; RANGES] {
        [
            self.jaw_y_closed,
            self.jaw_y_open,
            self.lip_funnel[0],
            self.lip_funnel[1],
            self.lip_pucker[0],
            self.lip_pucker[1],
            self.upper_lip_part[0],
            self.upper_lip_part[1],
            self.lower_lip_part[0],
            self.lower_lip_part[1],
            self.mouth_stretch[0],
            self.mouth_stretch[1],
            self.cheek_lift[0],
            self.cheek_lift[1],
            self.lip_push,
        ]
    }

    /// Interpolation du poids `primary_open` entre mâchoire fermée et ouverte.
    pub(crate) fn jaw_y(self, primary_open: f32) -> f32 {
        self.map([self.jaw_y_closed, self.jaw_y_open], primary_open)
    }

    pub(crate) fn map(self, range: [f32; 2], weight: f32) -> f32 {
        range[0] + (range[1] - range[0]) * weight.clamp(0., 1.)
    }
}

#[derive(Clone, Deserialize)]
struct Config {
    #[serde(default)]
    schema: u32,
    #[serde(default)]
    enabled: bool,
    /// Profil de mesure : tant qu'il est vrai, le solveur reste strictement inactif.
    #[serde(default)]
    probe_only: bool,
    #[serde(default)]
    debug_log: bool,
    chain_ik: ChainIk,
}

fn default_up() -> f32 { 0.012 }

pub(crate) fn mouth_settings() -> [f32; 3] {
    STATE.lock().ok().and_then(|s| s.as_ref().map(|state| state.mouth))
        .unwrap_or([default_up(), 0., 0.])
}

fn default_base_aim_weight() -> f32 {
    1.0
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct ChainIk {
    #[serde(default)]
    expression: oral_expression::Config,
    #[serde(default = "default_up")]
    mouth_offset_up_m: f32,
    #[serde(default)]
    mouth_offset_fwd_m: f32,
    #[serde(default)]
    mouth_pitch_deg: f32,
    channel_radius_m: f32,
    /// Aligne la base du solveur vers la bouche avant résolution (`0..=1`).
    #[serde(default = "default_base_aim_weight")]
    base_aim_weight: f32,
    /// Reprise telle quelle du schéma de `crates/chain_ik_solver/config.toml`.
    solver: toml::Value,
    face: FaceRanges,
}

impl Config {
    /// Le profil de mesure n'arme jamais le solveur : `probe_only` fige tout à zéro.
    fn armed(&self) -> bool {
        self.schema == 1 && self.enabled && !self.probe_only
    }
}

/// Configuration validée, prête à être publiée.
struct Loaded {
    expression: oral_expression::Config,
    mouth: [f32; 3],
    armed: bool,
    debug_log: bool,
    channel_radius_m: f32,
    base_aim_weight: f32,
    face: FaceRanges,
    solver_toml: String,
}

/// Lit et valide `config.toml`. `None` = relecture refusée, l'appelant conserve son état.
fn read(path: &Path) -> Option<Loaded> {
    let text = fs::read_to_string(path).ok()?;
    let cfg: Config = toml::from_str(&text).ok()?;
    let solver_toml = toml::to_string(&cfg.chain_ik.solver).ok()?;
    // Le schéma exact du solveur (`deny_unknown_fields`) doit accepter la table telle quelle.
    Solver::default().configure(&solver_toml).ok()?;
    let mouth = [cfg.chain_ik.mouth_offset_up_m, cfg.chain_ik.mouth_offset_fwd_m, cfg.chain_ik.mouth_pitch_deg];
    if !mouth.iter().all(|x| x.is_finite()) || mouth[0].abs() > 0.04
        || mouth[1].abs() > 0.04 || mouth[2].abs() > 45.0 {
        return None;
    }
    if !cfg.chain_ik.expression.valid() {
        return None;
    }
    Some(Loaded {
        expression: cfg.chain_ik.expression,
        mouth,
        armed: cfg.armed(),
        debug_log: cfg.debug_log,
        channel_radius_m: cfg.chain_ik.channel_radius_m.clamp(0.0001, 100.),
        base_aim_weight: cfg.chain_ik.base_aim_weight.clamp(0., 1.),
        face: cfg.chain_ik.face,
        solver_toml,
    })
}

/// Six derniers `Transform48` résolus, plus la dérivée première du mouvement.
struct ChainState {
    expression: oral_expression::Controller,
    mouth: [f32; 3],
    solver: Solver,
    face: FaceRanges,
    channel_radius_m: f32,
    base_aim_weight: f32,
    debug_log: bool,
    armed: bool,
    solved: Option<[Transform48; 6]>,
    bones: u8,
    motion: Option<Motion>,
    frames: u64,
    log: PathBuf,
    log_len: u64,
}

#[derive(Clone, Copy)]
struct Motion {
    stamp: Instant,
    base: Vec3,
    rotation: Quat,
    velocity: Vec3,
    omega: Vec3,
    linear: Vec3,
    angular: Vec3,
}

impl ChainState {
    fn new(loaded: Loaded, dir: &Path) -> Self {
        let mut solver = Solver::default();
        // Déjà validé par `read`, donc l'échec est impossible ici.
        let _ = solver.configure(&loaded.solver_toml);
        let log = dir.join("chain_ik.log");
        let state = Self {
            expression: oral_expression::Controller::new(loaded.expression),
            solver,
            mouth: loaded.mouth,
            face: loaded.face,
            channel_radius_m: loaded.channel_radius_m,
            base_aim_weight: loaded.base_aim_weight,
            debug_log: loaded.debug_log,
            armed: loaded.armed,
            solved: None,
            bones: 0,
            motion: None,
            frames: 0,
            log_len: fs::metadata(&log).map(|m| m.len()).unwrap_or(0),
            log,
        };
        state.publish_config();
        state.publish_outputs();
        state
    }

    /// Applique une configuration relue. Tout échec conserve l'état courant.
    fn apply(&mut self, loaded: Loaded) {
        if self.solver.configure(&loaded.solver_toml).is_err() {
            return;
        }
        self.expression.configure(loaded.expression);
        self.mouth = loaded.mouth;
        self.face = loaded.face;
        self.channel_radius_m = loaded.channel_radius_m;
        self.base_aim_weight = loaded.base_aim_weight;
        self.debug_log = loaded.debug_log;
        self.armed = loaded.armed;
        self.publish_config();
        if !self.armed {
            self.reset();
        }
    }

    fn publish_config(&self) {
        for (slot, value) in RANGE_ATOMS.iter().zip(self.face.slots()) {
            put(slot, value);
        }
        put(&BASE_AIM_WEIGHT, self.base_aim_weight);
        put(&ARMED, if self.armed { 1. } else { 0. });
    }

    fn publish_outputs(&self) {
        for (slot, value) in WEIGHT_ATOMS
            .iter()
            .zip(weight_array(*self.solver.cached_outputs()))
        {
            put(slot, value);
        }
        let valid = if self.solved.is_some() { 1. } else { 0. };
        put(&VALID, valid);
    }

    /// Un seul pas de solveur par tick de pose, puis cache des 6 `Transform48` résolus.
    fn advance(&mut self, frame: Frame) -> Option<[Transform48; 6]> {
        if !self.armed {
            self.reset();
            return None;
        }
        let now = Instant::now();
        let dt = match self.motion {
            Some(motion) => now.duration_since(motion.stamp).as_secs_f32(),
            None => 0.,
        };
        // Horloge saine, sinon 60 Hz : un `dt` nul n'initialiserait jamais la pose.
        let dt = if dt.is_finite() && (0.0005..=0.1).contains(&dt) {
            dt
        } else {
            1. / 60.
        };
        let (linear, angular) = self.accelerations(now, frame.base, frame.rotation, dt);
        let input = Input {
            base: frame.base,
            rotation: frame.rotation,
            linear_accel: linear,
            angular_accel: angular,
            entrance: frame.entrance,
            channel_rotation: frame.channel_rotation,
            channel_radius_m: self.channel_radius_m,
            valid: [true; 6],
        };
        self.solver.step(dt, input);
        self.solved = self.solver.transforms().copied();
        let metrics = self.solved.as_ref().map(|_| *self.solver.metrics()).unwrap_or_default();
        let expression = self.expression.step(metrics, frame.partner_local, dt);
        oral_expression::publish(expression);
        self.bones = frame.bones;
        ACTOR.store(frame.actor as u32, Release);
        self.publish_outputs();
        self.log_frame(&frame);
        self.solved
    }

    fn accelerations(&mut self, now: Instant, base: Vec3, rotation: Quat, dt: f32) -> (Vec3, Vec3) {
        let Some(prev) = self.motion else {
            self.motion = Some(Motion {
                stamp: now,
                base,
                rotation,
                velocity: Vec3::ZERO,
                omega: Vec3::ZERO,
                linear: Vec3::ZERO,
                angular: Vec3::ZERO,
            });
            return (Vec3::ZERO, Vec3::ZERO);
        };
        let velocity = (base - prev.base) / dt;
        // Rotation relative monde : `rot * prev⁻¹` s'applique dans le repère monde.
        let delta = (rotation * prev.rotation.conjugate()).normalize();
        let (axis, angle) = delta.to_axis_angle();
        let omega = axis * (angle / dt);
        let linear = prev
            .linear
            .lerp(((velocity - prev.velocity) / dt).clamp_length_max(ACCEL_MAX), SMOOTH);
        let angular = prev
            .angular
            .lerp(((omega - prev.omega) / dt).clamp_length_max(ACCEL_MAX), SMOOTH);
        self.motion = Some(Motion {
            stamp: now,
            base,
            rotation,
            velocity,
            omega,
            linear,
            angular,
        });
        (linear, angular)
    }

    /// Remise à zéro : un pas invalide (`valid: [false; 6]`) efface tout l'état du solveur.
    fn reset(&mut self) {
        let input = Input {
            valid: [false; 6],
            ..Input::default()
        };
        self.solver.step(0., input);
        self.expression.reset();
        oral_expression::publish(oral_expression::Pose::default());
        self.solved = None;
        self.motion = None;
        self.publish_outputs();
    }

    fn log_frame(&mut self, frame: &Frame) {
        self.frames = self.frames.wrapping_add(1);
        if !self.debug_log || !self.frames.is_multiple_of(LOG_EVERY) {
            return;
        }
        let metrics = *self.solver.metrics();
        let outputs = *self.solver.cached_outputs();
        let tip_mouth_m = self
            .solved
            .map(|solved| {
                let tip = Vec3::new(solved[5].pos[0], solved[5].pos[1], solved[5].pos[2]) - frame.base;
                (tip - frame.entrance).length()
            })
            .unwrap_or(f32::NAN);
        let line = format!(
            "actor={} frame={} depth_m={:.4} tip_mouth_m={:.4} primary_open={:.3} jaw_y={:.3} chain={}/6 valid={} engagement={:.3} base_m={:.4} reach_m={:.4}\n",
            frame.actor,
            self.frames,
            metrics.depth_m,
            tip_mouth_m,
            outputs.primary_open,
            self.face.jaw_y(outputs.primary_open),
            self.bones,
            self.solved.is_some(),
            metrics.engagement,
            (frame.entrance - frame.base).length(),
            chain_ik_solver::LENGTHS_M.iter().sum::<f32>(),
        );
        self.write_log(&line);
    }

    fn write_log(&mut self, line: &str) {
        if self.log_len > LOG_MAX_BYTES {
            let _ = fs::remove_file(&self.log);
            self.log_len = 0;
        }
        let Ok(mut file) = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.log)
        else {
            return;
        };
        if file.write_all(line.as_bytes()).is_ok() {
            self.log_len += line.len() as u64;
        }
    }
}

fn weight_array(o: ScalarOutputs) -> [f32; WEIGHTS] {
    [
        o.primary_open,
        o.funnel_wrap,
        o.pucker_seal,
        o.part_upper,
        o.part_lower,
        o.lateral_stretch,
        o.cheek_tension,
        o.secondary_retract[0],
        o.secondary_retract[1],
        o.secondary_retract[2],
    ]
}

fn sane(t: &Transform48) -> bool {
    t.pos.iter().all(|v| v.is_finite() && v.abs() <= 1e5)
        && t.rot.iter().all(|v| v.is_finite())
        && t.rot.iter().map(|v| v * v).sum::<f32>() > 1e-6
        && t.scale.is_finite()
        && t.scale > 0.
}

/// Dossier d'instance, par priorité : surcharge runtime, dossier réel de `bbc_mods.dll`
/// (seulement s'il contient un `config.toml`), puis chemin figé à la compilation et dépôt.
///
/// La variable runtime passe **avant** `option_env!` : un chemin figé au build ne doit jamais
/// masquer un `config.toml` livré à côté de la DLL.
fn instance_dir() -> Option<PathBuf> {
    choose(
        std::env::var_os("VISF_PROBE_INSTANCE_DIR")
            .filter(|d| !d.is_empty())
            .map(PathBuf::from),
        module_dir(),
        option_env!("VISF_PROBE_INSTANCE_DIR").map(PathBuf::from),
        Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2),
    )
}

fn choose(
    runtime: Option<PathBuf>,
    dll: Option<PathBuf>,
    frozen: Option<PathBuf>,
    manifest: Option<&Path>,
) -> Option<PathBuf> {
    runtime
        .or_else(|| dll.filter(|dir| dir.join("config.toml").is_file()))
        .or(frozen)
        .or_else(|| manifest.map(Path::to_path_buf))
}

/// Dossier de la DLL qui contient ce code, sans dépendre du nom de fichier.
fn module_dir() -> Option<PathBuf> {
    use windows_sys::Win32::{
        Foundation::HMODULE,
        System::LibraryLoader::{
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            GetModuleFileNameW, GetModuleHandleExW,
        },
    };
    let mut module: HMODULE = std::ptr::null_mut();
    let flags =
        GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
    // Adresse d'une fonction de ce module : identifie la DLL sans la charger ni la nommer.
    let address = module_dir as *const () as *const u16;
    if unsafe { GetModuleHandleExW(flags, address, &mut module) } == 0 {
        return None;
    }
    let mut buf = [0u16; 1024];
    let len = unsafe { GetModuleFileNameW(module, buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if len == 0 || len >= buf.len() {
        return None;
    }
    let path = String::from_utf16_lossy(&buf[..len]);
    Path::new(&path).parent().map(Path::to_path_buf)
}

fn mtime(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// Une seule lecture pour toute la chaîne, y compris `[chain_ik.expression]`.
/// Les fichiers invalides sont ignorés jusqu'à la prochaine sauvegarde.
/// Une écriture concurrente pendant la lecture sera reprise au prochain tour.
fn read_changed(path: &Path, seen: &mut Option<SystemTime>) -> Option<Loaded> {
    let stamp = mtime(path);
    if stamp == *seen {
        return None;
    }
    *seen = stamp;
    stamp?;
    let loaded = read(path)?;
    (mtime(path) == stamp).then_some(loaded)
}

fn watch(path: PathBuf, mut seen: Option<SystemTime>) {
    loop {
        std::thread::sleep(POLL);
        let Some(loaded) = read_changed(&path, &mut seen) else { continue };
        let Ok(mut guard) = STATE.lock() else { continue };
        if let Some(state) = guard.as_mut() {
            state.apply(loaded);
        }
    }
}

/// Résout le dossier, charge la configuration puis démarre la surveillance. Un `config.toml`
/// absent ou invalide laisse le module inerte (`armed = 0`, `valid = 0`, aucun journal).
pub(crate) fn init() {
    let Some(dir) = instance_dir() else { return };
    let _ = boot(&dir, true);
}

/// Démarre l'état depuis `dir` et, en production, la surveillance du `mtime`.
///
/// Renvoie `true` si le solveur est armé. Un fichier absent ou invalide renvoie `false`
/// sans toucher l'état : le hot-reload garde la dernière configuration valide connue.
fn boot(dir: &Path, watch_config: bool) -> bool {
    let path = dir.join("config.toml");
    let seen = mtime(&path);
    let Some(loaded) = read(&path) else { return false };
    let armed = loaded.armed;
    let Ok(mut guard) = STATE.lock() else { return false };
    if guard.is_some() {
        return false;
    }
    *guard = Some(ChainState::new(loaded, dir));
    drop(guard);
    if watch_config {
        let _ = std::thread::Builder::new()
            .name("visf-chain-ik-config".into())
            .spawn(move || watch(path, seen));
    }
    armed
}

/// Même démarrage que [`init`], sans thread de surveillance : réservé aux tests, qui ne
/// doivent laisser aucun thread derrière eux.
#[cfg(test)]
pub(crate) fn boot_for_test(dir: &Path) -> bool {
    boot(dir, false)
}

/// Un seul pas de solveur pour ce tick de pose ; renvoie les 6 `Transform48` résolus.
/// `None` = solveur inactif ou entrée refusée : l'appelant garde le comportement stock.
pub(crate) fn step(frame: Frame) -> Option<[Transform48; 6]> {
    let Ok(mut guard) = STATE.lock() else { return None };
    guard.as_mut()?.advance(frame)
}

/// Efface le solveur et republie des sorties neutres.
pub(crate) fn reset() {
    let Ok(mut guard) = STATE.lock() else { return };
    if let Some(state) = guard.as_mut() {
        state.reset();
    }
}

/// Les 10 poids scalaires, dans l'ordre de [`weights`].
pub(crate) fn outputs() -> [f32; WEIGHTS] {
    std::array::from_fn(|i| get(&WEIGHT_ATOMS[i]))
}

/// Mêmes poids, nommés.
pub(crate) fn weights() -> Weights {
    let w = outputs();
    Weights {
        primary_open: w[0],
        funnel_wrap: w[1],
        pucker_seal: w[2],
        part_upper: w[3],
        part_lower: w[4],
        lateral_stretch: w[5],
        cheek_tension: w[6],
        secondary_retract: [w[7], w[8], w[9]],
    }
}

/// Plages `[chain_ik.face]` courantes (dernière configuration valide).
pub(crate) fn face() -> FaceRanges {
    let v: [f32; RANGES] = std::array::from_fn(|i| get(&RANGE_ATOMS[i]));
    FaceRanges {
        jaw_y_closed: v[0],
        jaw_y_open: v[1],
        lip_funnel: [v[2], v[3]],
        lip_pucker: [v[4], v[5]],
        upper_lip_part: [v[6], v[7]],
        lower_lip_part: [v[8], v[9]],
        mouth_stretch: [v[10], v[11]],
        cheek_lift: [v[12], v[13]],
        lip_push: v[14],
    }
}

/// `true` seulement si `schema == 1 && enabled && !probe_only`.
pub(crate) fn armed() -> bool {
    get(&ARMED) > 0.5
}

/// Poids d'alignement de la base vers la bouche, borné à `[0, 1]`.
pub(crate) fn base_aim_weight() -> f32 {
    get(&BASE_AIM_WEIGHT).clamp(0., 1.)
}

/// `true` seulement si les 6 os ont été résolus pour la frame courante.
pub(crate) fn valid() -> bool {
    get(&VALID) > 0.5
}

/// Acteur piloté par la dernière frame valide.
pub(crate) fn actor() -> Option<usize> {
    let actor = ACTOR.load(Acquire);
    (actor != u32::MAX).then_some(actor as usize)
}

/// Dernière pose résolue (6 os) : réappliquée telle quelle hors tick de pose.
pub(crate) fn cached() -> Option<[Transform48; 6]> {
    STATE.lock().ok()?.as_ref().and_then(|state| state.solved)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn withdrawal_keeps_tip_guided_across_lip_plane() {
        let cfg: Config = toml::from_str(include_str!("../../../../config.toml")).unwrap();
        let mut solver = Solver::default();
        solver.configure(&toml::to_string(&cfg.chain_ik.solver).unwrap()).unwrap();
        let reach = chain_ik_solver::LENGTHS_M.iter().sum::<f32>();
        // Stabilisation sous gravité, retrait jusqu'à 10 mm hors portée puis retour.
        for n in 0..=240 {
            let t = (1. - (n as f32 - 150.).abs() / 60.).max(0.);
            let entrance = Vec3::X * (reach - 0.065 + t * 0.075);
            solver.step(1. / 120., Input {
                entrance,
                channel_radius_m: cfg.chain_ik.channel_radius_m,
                ..Input::default()
            });
            if n >= 90 {
                let tip = Vec3::from_array(solver.transforms().unwrap()[5].pos);
                let gap = tip.distance(entrance);
                let engagement = solver.metrics().engagement;
                assert!(engagement > 0.15, "tick {n}: engagement={engagement}, gap={gap}");
                assert!(gap < (reach - entrance.x).abs() + 0.018, "tick {n}: gap={gap}");
                assert!(solver.cached_outputs().primary_open > 0.05);
            }
        }
        solver.step(0.05, Input::default());
        assert_eq!(solver.metrics().engagement, 0.);
    }

    #[test]
    fn shipped_config_matches_solver_schema() {
        let cfg: Config = toml::from_str(include_str!("../../../../config.toml")).unwrap();
        let solver_toml = toml::to_string(&cfg.chain_ik.solver).unwrap();
        let mut solver = Solver::default();
        solver.configure(&solver_toml).unwrap();
        assert_eq!(
            solver.capsule_radii_m(),
            [0.019, 0.020, 0.022, 0.021, 0.019, 0.016]
        );
        assert_eq!(cfg.chain_ik.channel_radius_m, 0.026);
        assert_eq!(cfg.chain_ik.base_aim_weight.clamp(0., 1.), 1.0);
        assert_eq!(cfg.chain_ik.face.jaw_y(0.), -0.45);
        assert_eq!(cfg.chain_ik.face.jaw_y(1.), -1.38);
        assert_eq!(cfg.chain_ik.face.slots()[RANGES - 1], 0.);
    }

    #[test]
    fn probe_only_keeps_solver_inert() {
        let raw = include_str!("../../../../config.toml");
        let armed = |text: &str| toml::from_str::<Config>(text).unwrap().armed();
        assert!(!armed(raw), "profil livré : désactivé et sonde");
        let enabled = raw.replacen("enabled = false", "enabled = true", 1);
        assert!(!armed(&enabled), "probe_only = true doit rester inerte");
        let live = enabled.replacen("probe_only = true", "probe_only = false", 1);
        assert!(armed(&live));
        assert!(!armed(&live.replacen("schema = 1", "schema = 2", 1)));
    }

    #[test]
    fn instance_dir_prefers_runtime_then_dll_config() {
        let dir = std::env::temp_dir().join(format!(
            "chain-ik-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let dll = dir.join("dll");
        fs::create_dir_all(&dll).unwrap();
        let frozen = Some(PathBuf::from("frozen"));
        let manifest = Some(Path::new("manifest"));
        let dll_dir = Some(dll.clone());
        // Sans `config.toml` à côté de la DLL, le chemin figé l'emporte.
        assert_eq!(
            choose(None, dll_dir.clone(), frozen.clone(), manifest),
            frozen
        );
        // Un `config.toml` livré avec la DLL passe avant le chemin figé.
        fs::write(dll.join("config.toml"), "").unwrap();
        assert_eq!(
            choose(None, dll_dir.clone(), frozen.clone(), manifest),
            dll_dir
        );
        // La surcharge runtime passe avant tout, même sans `config.toml`.
        assert_eq!(
            choose(Some(PathBuf::from("runtime")), dll_dir, frozen, manifest),
            Some(PathBuf::from("runtime"))
        );
        let _ = fs::remove_dir_all(&dir);
    }

    fn scratch(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "{tag}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    #[test]
    fn expression_reload_tracks_saved_edits_and_recovers_from_invalid_toml() {
        let dir = scratch("expression-reload");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        let mut profile: toml::Value = toml::from_str(include_str!("../../../../config.toml")).unwrap();
        profile["chain_ik"].as_table_mut().unwrap().remove("expression");
        let profile = toml::to_string(&profile).unwrap();
        let save = |seconds: u64, text: &str| {
            fs::write(&path, format!("{profile}\n[chain_ik.expression]\n{text}\n")).unwrap();
            let stamp = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000 + seconds);
            fs::File::options().write(true).open(&path).unwrap().set_modified(stamp).unwrap();
        };
        let mut seen = None;
        save(0, "jaw_gain = 0.30\nsquint = 0.40\nactive_hz = 0.65");
        let first = read_changed(&path, &mut seen).unwrap().expression;
        let mut layer = oral_expression::Controller::new(first);
        assert!(read_changed(&path, &mut seen).is_none());
        let metrics = chain_ik_solver::Metrics {
            engagement: 1., depth_m: 0.12, ..Default::default()
        };
        let step = |layer: &mut oral_expression::Controller| {
            layer.step(metrics, None, 1. / 60.).fallback(0.)
        };
        for _ in 0..60 {
            step(&mut layer);
        }
        for (i, broken) in [(1, "jaw_gain = ["), (2, "squint = 2.0"), (3, "active_hz = nan")] {
            save(i, broken);
            assert!(read_changed(&path, &mut seen).is_none());
            assert!((step(&mut layer) - 0.30).abs() < 0.001);
        }
        save(4, "jaw_gain = 0.12\nsquint = 0.20\nactive_hz = 0.45");
        let edit = read_changed(&path, &mut seen).unwrap();
        layer.configure(edit.expression);
        // Le ressort déjà stabilisé n'est pas réinitialisé par la relecture.
        assert!((step(&mut layer) - 0.12).abs() < 0.001);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn invalid_reload_keeps_previous_config() {
        let dir = scratch("chain-ik-reload");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        let good = include_str!("../../../../config.toml");
        fs::write(&path, good).unwrap();
        let first = read(&path).expect("profil livré valide");
        assert_eq!(first.face.jaw_y_open, -1.38);
        assert_eq!(first.base_aim_weight, 1.0);
        assert!(!first.armed);

        // TOML cassé ou champ inconnu (`[chain_ik]`, `[chain_ik.face]`, schéma solveur) :
        // chaque relecture est refusée, donc `watch` conserve l'état valide précédent.
        for broken in [
            String::from("schema = 1\nenabled = ["),
            good.replacen(
                "channel_radius_m = 0.026",
                "channel_radius_m = 0.026\ninconnu = 1",
                1,
            ),
            good.replacen("lip_push = 0.0", "lip_push = 0.0\ninconnu = 1.0", 1),
            good.replacen("gravity = 9.81", "gravity = 9.81\ninconnu = 1", 1),
        ] {
            fs::write(&path, &broken).unwrap();
            assert!(read(&path).is_none(), "relecture refusée : {broken}");
        }

        // Un schéma non supporté reste lisible, mais laisse le solveur inerte.
        fs::write(&path, good.replacen("schema = 1", "schema = 2", 1)).unwrap();
        assert!(!read(&path).unwrap().armed);

        // Fichier à nouveau valide : même configuration que l'état conservé.
        fs::write(&path, good).unwrap();
        let again = read(&path).unwrap();
        assert_eq!(again.face.jaw_y_closed, first.face.jaw_y_closed);
        assert_eq!(again.channel_radius_m, first.channel_radius_m);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn channel_tuning_reload_validates_all_five_fields() {
        let dir = scratch("channel-tuning");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        let mut profile: toml::Value = toml::from_str(include_str!("../../../../config.toml")).unwrap();
        let ik = &mut profile["chain_ik"];
        ik["mouth_offset_up_m"] = 0.016.into();
        ik["mouth_offset_fwd_m"] = (-0.003).into();
        ik["mouth_pitch_deg"] = 5.0.into();
        ik["solver"]["curvature_smooth"] = 0.42.into();
        ik["solver"]["max_joint_bend_deg"] = 17.0.into();
        let text = toml::to_string(&profile).unwrap();
        fs::write(&path, &text).unwrap();
        let cfg = read(&path).unwrap();
        assert_eq!(cfg.mouth, [0.016, -0.003, 5.0]);
        let solver: toml::Value = toml::from_str(&cfg.solver_toml).unwrap();
        assert_eq!(solver["curvature_smooth"].as_float(), Some(0.42));
        assert_eq!(solver["max_joint_bend_deg"].as_float(), Some(17.0));
        for (field, invalid) in [
            ("mouth_offset_up_m", f64::NAN),
            ("curvature_smooth", 1.1),
            ("max_joint_bend_deg", -1.0),
        ] {
            let mut broken = profile.clone();
            let ik = &mut broken["chain_ik"];
            if field == "mouth_offset_up_m" {
                ik[field] = invalid.into();
            } else {
                ik["solver"][field] = invalid.into();
            }
            fs::write(&path, toml::to_string(&broken).unwrap()).unwrap();
            assert!(read(&path).is_none());
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn base_aim_weight_defaults_and_clamps_on_reload() {
        let dir = scratch("chain-ik-aim-weight");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        let good = include_str!("../../../../config.toml");

        // Ancien profil sans le champ : défaut 1.0.
        let missing = good
            .lines()
            .filter(|line| !line.trim_start().starts_with("base_aim_weight"))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(!missing.contains("base_aim_weight"));
        fs::write(&path, missing).unwrap();
        assert_eq!(read(&path).unwrap().base_aim_weight, 1.0);

        // Valeur relue puis bornée à [0, 1], comme en hot-reload.
        for (raw, expected) in [("0.35", 0.35), ("2.5", 1.0), ("-3.0", 0.0)] {
            fs::write(
                &path,
                good.replace("base_aim_weight = 1.0", &format!("base_aim_weight = {raw}")),
            )
            .unwrap();
            assert_eq!(read(&path).unwrap().base_aim_weight, expected);
        }
        let _ = fs::remove_dir_all(&dir);
    }
}
