use serde::Deserialize;
use std::path::Path;

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Config {
    #[serde(default = "smooth_default")]
    pub curvature_smooth: f32,
    #[serde(default = "bend_default")]
    pub max_joint_bend_deg: f32,
    pub capsule_radii_m: [f32; 6],
    pub omega_0: [f32; 5],
    pub zeta: [f32; 5],
    pub cone_rad: [f32; 5],
    pub gravity: f32,
    pub fade_m: f32,
    pub compliance: f32,
    pub response_s: f32,
    pub depth_m: f32,
    pub radius_m: f32,
    pub angle_rad: f32,
    pub speed_m_s: f32,
    pub curves: Curves,
}
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Curves {
    pub primary_open: [f32; 2],
    pub funnel_wrap: [f32; 2],
    pub pucker_seal: [f32; 2],
    pub part_upper: [f32; 2],
    pub part_lower: [f32; 2],
    pub lateral_stretch: [f32; 2],
    pub cheek_tension: [f32; 2],
    pub secondary_retract: [[f32; 2]; 3],
}
fn smooth_default() -> f32 {
    0.5
}
fn bend_default() -> f32 {
    20.
}

impl Config {
    pub fn parse(s: &str) -> Result<Self, String> {
        let c: Self = toml::from_str(s).map_err(|e| e.to_string())?;
        fn check(name: &str, xs: &[f32], lo: f32, hi: f32) -> Result<(), String> {
            if xs.iter().all(|v| (lo..=hi).contains(v)) {
                Ok(())
            } else {
                Err(format!("{name} hors de [{lo}, {hi}]"))
            }
        }
        check("capsule_radii_m", &c.capsule_radii_m, 0.0001, 1.)?;
        check("omega_0", &c.omega_0, 0.1, 1000.)?;
        check("zeta", &c.zeta, 0., 20.)?;
        check("cone_rad", &c.cone_rad, 0.001, std::f32::consts::PI)?;
        check("curvature_smooth", &[c.curvature_smooth], 0., 1.)?;
        check("max_joint_bend_deg", &[c.max_joint_bend_deg], 1., 90.)?;
        check("gravity", &[c.gravity], 0., 100.)?;
        check("compliance", &[c.compliance], 0., 1.)?;
        check(
            "échelles",
            &[
                c.fade_m,
                c.response_s,
                c.depth_m,
                c.radius_m,
                c.angle_rad,
                c.speed_m_s,
            ],
            0.00001,
            100.,
        )?;
        let k = &c.curves;
        for [gain, power] in [
            k.primary_open,
            k.funnel_wrap,
            k.pucker_seal,
            k.part_upper,
            k.part_lower,
            k.lateral_stretch,
            k.cheek_tension,
        ]
        .into_iter()
        .chain(k.secondary_retract)
        {
            check("gain", &[gain], 0., 10.)?;
            check("exposant", &[power], 0.1, 10.)?;
        }
        Ok(c)
    }
}
impl crate::Solver {
    /// Relire à chaque notification du fichier. Un échec conserve tous les réglages.
    pub fn reload(&mut self, path: impl AsRef<Path>) -> Result<(), String> {
        self.configure(&std::fs::read_to_string(path).map_err(|e| e.to_string())?)
    }
    pub fn configure(&mut self, toml: &str) -> Result<(), String> {
        self.cfg = Config::parse(toml)?;
        Ok(())
    }
    pub fn capsule_radii_m(&self) -> [f32; 6] {
        self.cfg.capsule_radii_m
    }
}
