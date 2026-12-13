//! Customizable keyboard & controller bindings for VISF (`mods/intimacy`).
//!
//! Persists to `<launcher_root>\intimacy-keys.ini` (parent of `bin\` on LARP, or beside `vodka.exe`
//! on flat VODKA layouts; override with `BBC_INTIMACY_KEYS_INI`). Supports:
//! - 4 built-in keyboard presets (`Default`, `TKL / 60% (No Numpad)`, `VODKA-Safe (No F7/F10)`,
//!   and `VODKA + TKL`), plus per-action live rebinding from Pause Menu > Mod Settings > Intimacy
//!   or BBC Mod Manager.
//! - Automatic hot-reload whenever `intimacy-keys.ini` changes on disk (every ~1.5s).
//! - Controller modifier swap (`LB Actions / RB Move` vs `RB Actions / LB Move`).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Instant, SystemTime};

use crate::gamepad;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    OpenModal,
    QuickStart,
    EndScene,
    SpendTime,
    SendHome,
    NextStage,
    PrevStage,
    NextPack,
    SpeedUp,
    SpeedDown,
    CycleCamera,
    CycleOutfit,
    CamYawLeft,
    CamYawRight,
    CamPitchUp,
    CamPitchDown,
    CamZoomIn,
    CamZoomOut,
    ErectDown,
    ErectUp,
    NudgeTarget,
    NudgeLeft,
    NudgeRight,
    NudgeForward,
    NudgeBack,
    NudgeDown,
    NudgeUp,
    NudgeRotLeft,
    NudgeRotRight,
    NudgeReset,
}

impl Action {
    pub const ALL: &'static [Action] = &[
        Action::OpenModal,
        Action::QuickStart,
        Action::EndScene,
        Action::SpendTime,
        Action::SendHome,
        Action::NextStage,
        Action::PrevStage,
        Action::NextPack,
        Action::SpeedUp,
        Action::SpeedDown,
        Action::CycleCamera,
        Action::CycleOutfit,
        Action::CamYawLeft,
        Action::CamYawRight,
        Action::CamPitchUp,
        Action::CamPitchDown,
        Action::CamZoomIn,
        Action::CamZoomOut,
        Action::ErectDown,
        Action::ErectUp,
        Action::NudgeTarget,
        Action::NudgeLeft,
        Action::NudgeRight,
        Action::NudgeForward,
        Action::NudgeBack,
        Action::NudgeDown,
        Action::NudgeUp,
        Action::NudgeRotLeft,
        Action::NudgeRotRight,
        Action::NudgeReset,
    ];

    pub const fn ini_key(self) -> &'static str {
        match self {
            Self::OpenModal => "open_modal",
            Self::QuickStart => "quick_start",
            Self::EndScene => "end_scene",
            Self::SpendTime => "spend_time",
            Self::SendHome => "send_home",
            Self::NextStage => "next_stage",
            Self::PrevStage => "prev_stage",
            Self::NextPack => "next_pack",
            Self::SpeedUp => "speed_up",
            Self::SpeedDown => "speed_down",
            Self::CycleCamera => "cycle_camera",
            Self::CycleOutfit => "cycle_outfit",
            Self::CamYawLeft => "cam_yaw_left",
            Self::CamYawRight => "cam_yaw_right",
            Self::CamPitchUp => "cam_pitch_up",
            Self::CamPitchDown => "cam_pitch_down",
            Self::CamZoomIn => "cam_zoom_in",
            Self::CamZoomOut => "cam_zoom_out",
            Self::ErectDown => "erect_down",
            Self::ErectUp => "erect_up",
            Self::NudgeTarget => "nudge_target",
            Self::NudgeLeft => "nudge_left",
            Self::NudgeRight => "nudge_right",
            Self::NudgeForward => "nudge_forward",
            Self::NudgeBack => "nudge_back",
            Self::NudgeDown => "nudge_down",
            Self::NudgeUp => "nudge_up",
            Self::NudgeRotLeft => "nudge_rot_left",
            Self::NudgeRotRight => "nudge_rot_right",
            Self::NudgeReset => "nudge_reset",
        }
    }

    pub const fn idx(self) -> usize {
        self as usize
    }

    pub fn from_ini_key(k: &str) -> Option<Self> {
        let low = k.trim().to_ascii_lowercase();
        Self::ALL.iter().copied().find(|a| a.ini_key() == low)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    Default = 0,
    Tkl = 1,
    VodkaSafe = 2,
    VodkaTkl = 3,
    Custom = 4,
}

impl Preset {
    pub const fn id(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Tkl => "tkl",
            Self::VodkaSafe => "vodka_safe",
            Self::VodkaTkl => "vodka_tkl",
            Self::Custom => "custom",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Default => "Default (Full KB)",
            Self::Tkl => "TKL / 60% (No Numpad)",
            Self::VodkaSafe => "VODKA-Safe (No F7/F10)",
            Self::VodkaTkl => "VODKA + TKL",
            Self::Custom => "Custom (intimacy-keys.ini)",
        }
    }

    pub fn from_id(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "default" => Some(Self::Default),
            "tkl" | "60" | "no_numpad" => Some(Self::Tkl),
            "vodka" | "vodka_safe" | "vodka-safe" => Some(Self::VodkaSafe),
            "vodka_tkl" | "vodka-tkl" => Some(Self::VodkaTkl),
            "custom" => Some(Self::Custom),
            _ => None,
        }
    }

    pub fn from_choice_idx(i: usize) -> Self {
        match i {
            0 => Self::Default,
            1 => Self::Tkl,
            2 => Self::VodkaSafe,
            3 => Self::VodkaTkl,
            _ => Self::Custom,
        }
    }
}

/// Up to 2 virtual-key codes per action (0 = unbound).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyPair(pub i32, pub i32);

impl KeyPair {
    pub const NONE: Self = Self(0, 0);

    pub const fn single(vk: i32) -> Self {
        Self(vk, 0)
    }

    pub const fn dual(a: i32, b: i32) -> Self {
        Self(a, b)
    }

    pub fn format_ini(self) -> String {
        match (self.0, self.1) {
            (0, 0) => "None".to_owned(),
            (a, 0) => vk_to_name(a),
            (0, b) => vk_to_name(b),
            (a, b) => format!("{}, {}", vk_to_name(a), vk_to_name(b)),
        }
    }

    pub fn parse_ini(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("none") || trimmed == "0" {
            return Some(Self::NONE);
        }
        let mut parts = trimmed.split(',').map(str::trim).filter(|s| !s.is_empty());
        let first = name_to_vk(parts.next()?)?;
        let second = match parts.next() {
            Some(s) => name_to_vk(s).unwrap_or(0),
            None => 0,
        };
        if first == 0 && second != 0 {
            Some(Self(second, 0))
        } else if first == second {
            Some(Self(first, 0))
        } else {
            Some(Self(first, second))
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PadAction {
    SpendTime,
    SendHome,
    OpenModal,
    QuickStart,
    EndScene,
    NextStage,
    PrevStage,
    NextPack,
    SpeedUp,
    SpeedDown,
    CycleCamera,
    CycleOutfit,
    MoveMod,
    ResetPos,
    ErectUp,
    ErectDown,
}

impl PadAction {
    pub const ALL: &'static [PadAction] = &[
        PadAction::SpendTime,
        PadAction::SendHome,
        PadAction::OpenModal,
        PadAction::QuickStart,
        PadAction::EndScene,
        PadAction::NextStage,
        PadAction::PrevStage,
        PadAction::NextPack,
        PadAction::SpeedUp,
        PadAction::SpeedDown,
        PadAction::CycleCamera,
        PadAction::CycleOutfit,
        PadAction::MoveMod,
        PadAction::ResetPos,
        PadAction::ErectUp,
        PadAction::ErectDown,
    ];

    pub const fn ini_key(self) -> &'static str {
        match self {
            Self::SpendTime => "pad_spend_time",
            Self::SendHome => "pad_send_home",
            Self::OpenModal => "pad_open_modal",
            Self::QuickStart => "pad_quick_start",
            Self::EndScene => "pad_end_scene",
            Self::NextStage => "pad_next_stage",
            Self::PrevStage => "pad_prev_stage",
            Self::NextPack => "pad_next_pack",
            Self::SpeedUp => "pad_speed_up",
            Self::SpeedDown => "pad_speed_down",
            Self::CycleCamera => "pad_cycle_camera",
            Self::CycleOutfit => "pad_cycle_outfit",
            Self::MoveMod => "pad_move_mod",
            Self::ResetPos => "pad_reset_pos",
            Self::ErectUp => "pad_erect_up",
            Self::ErectDown => "pad_erect_down",
        }
    }

    pub const fn idx(self) -> usize {
        self as usize
    }

    pub fn from_ini_key(k: &str) -> Option<Self> {
        let low = k.trim().to_ascii_lowercase();
        Self::ALL.iter().copied().find(|a| a.ini_key() == low)
    }
}

/// Controller binding: optional `modifier` bit + primary `button` bit (0 = unbound).
/// Supports single buttons (`Y`, `R3`, `RB`) and 2-button combos (`LB+DpadUp`, `LB+B`, `RB+L3`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PadBind {
    pub modifier: u32,
    pub button: u32,
}

impl PadBind {
    pub const NONE: Self = Self { modifier: 0, button: 0 };

    pub const fn single(button: u32) -> Self {
        Self { modifier: 0, button }
    }

    pub const fn combo(modifier: u32, button: u32) -> Self {
        Self { modifier, button }
    }

    pub fn format_ini(self) -> String {
        match (self.modifier, self.button) {
            (_, 0) => "None".to_owned(),
            (0, b) => pad_btn_to_name(b).to_owned(),
            (m, b) => format!("{}+{}", pad_btn_to_name(m), pad_btn_to_name(b)),
        }
    }

    pub fn parse_ini(raw: &str) -> Option<Self> {
        let t = raw.trim();
        if t.is_empty() || t.eq_ignore_ascii_case("none") || t == "0" {
            return Some(Self::NONE);
        }
        if let Some((m_s, b_s)) = t.split_once('+') {
            let m = name_to_pad_btn(m_s)?;
            let b = name_to_pad_btn(b_s)?;
            if b == 0 {
                return Some(Self::NONE);
            }
            if m == 0 || m == b {
                return Some(Self::single(b));
            }
            Some(Self::combo(m, b))
        } else {
            let b = name_to_pad_btn(t)?;
            Some(Self::single(b))
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bindings {
    pub preset: Preset,
    pub controller_swap_modifiers: bool,
    pub keys: [KeyPair; Action::ALL.len()],
    pub pad: [PadBind; PadAction::ALL.len()],
}

impl Bindings {
    pub fn for_preset(preset: Preset) -> Self {
        let mut keys = [KeyPair::NONE; Action::ALL.len()];
        // Core actions (Default)
        keys[Action::OpenModal.idx()] = KeyPair::single(0x76); // F7
        keys[Action::QuickStart.idx()] = KeyPair::single(0x77); // F8
        keys[Action::EndScene.idx()] = KeyPair::dual(0x08, 0x79); // Backspace, F10
        // Bootycall hangout prompts: None = use GTA 6 native CUiPrompt button ([Y/F] and [X/R]);
        // bind any key here (e.g. E / G) to also trigger with a custom keyboard hotkey.
        keys[Action::SpendTime.idx()] = KeyPair::NONE;
        keys[Action::SendHome.idx()] = KeyPair::NONE;
        keys[Action::NextStage.idx()] = KeyPair::dual(0xDD, 0x21); // ], PageUp
        keys[Action::PrevStage.idx()] = KeyPair::dual(0xDB, 0x22); // [, PageDown
        keys[Action::NextPack.idx()] = KeyPair::NONE;
        keys[Action::SpeedUp.idx()] = KeyPair::dual(0xBB, 0x6B); // Plus (=), NumpadAdd
        keys[Action::SpeedDown.idx()] = KeyPair::dual(0xBD, 0x6D); // Minus (-), NumpadSub
        keys[Action::CycleCamera.idx()] = KeyPair::single(0x75); // F6
        keys[Action::CycleOutfit.idx()] = KeyPair::single(0x78); // F9

        // Orbit camera (I/J/K/L + O/P)
        keys[Action::CamYawLeft.idx()] = KeyPair::single(b'J' as i32);
        keys[Action::CamYawRight.idx()] = KeyPair::single(b'L' as i32);
        keys[Action::CamPitchUp.idx()] = KeyPair::single(b'I' as i32);
        keys[Action::CamPitchDown.idx()] = KeyPair::single(b'K' as i32);
        keys[Action::CamZoomIn.idx()] = KeyPair::single(b'O' as i32);
        keys[Action::CamZoomOut.idx()] = KeyPair::single(b'P' as i32);

        // Positioning & erection (Full KB Numpad)
        keys[Action::ErectDown.idx()] = KeyPair::single(0x61); // Numpad1
        keys[Action::ErectUp.idx()] = KeyPair::single(0x63); // Numpad3
        keys[Action::NudgeTarget.idx()] = KeyPair::single(0x60); // Numpad0
        keys[Action::NudgeLeft.idx()] = KeyPair::single(0x64); // Numpad4
        keys[Action::NudgeRight.idx()] = KeyPair::single(0x66); // Numpad6
        keys[Action::NudgeForward.idx()] = KeyPair::single(0x68); // Numpad8
        keys[Action::NudgeBack.idx()] = KeyPair::single(0x62); // Numpad2
        keys[Action::NudgeDown.idx()] = KeyPair::single(0x67); // Numpad7
        keys[Action::NudgeUp.idx()] = KeyPair::single(0x69); // Numpad9
        keys[Action::NudgeRotLeft.idx()] = KeyPair::single(0x6F); // NumpadDiv
        keys[Action::NudgeRotRight.idx()] = KeyPair::single(0x6A); // NumpadMul
        keys[Action::NudgeReset.idx()] = KeyPair::single(0x65); // Numpad5

        // Apply VODKA-Safe overrides (avoid VODKA native F7 First Person & F10 Overlay)
        if matches!(preset, Preset::VodkaSafe | Preset::VodkaTkl) {
            keys[Action::OpenModal.idx()] = KeyPair::single(0x74); // F5
            keys[Action::EndScene.idx()] = KeyPair::single(0x08); // Backspace
        }

        // Apply TKL / 60% overrides (zero Numpad keys required)
        if matches!(preset, Preset::Tkl | Preset::VodkaTkl) {
            keys[Action::SpeedUp.idx()] = KeyPair::single(0xBB); // Plus (=)
            keys[Action::SpeedDown.idx()] = KeyPair::single(0xBD); // Minus (-)
            keys[Action::ErectDown.idx()] = KeyPair::single(0xBA); // Semicolon (;)
            keys[Action::ErectUp.idx()] = KeyPair::single(0xDE); // Quote (')
            keys[Action::NudgeTarget.idx()] = KeyPair::single(0xDC); // Backslash (\)
            keys[Action::NudgeLeft.idx()] = KeyPair::single(0x25); // Left
            keys[Action::NudgeRight.idx()] = KeyPair::single(0x27); // Right
            keys[Action::NudgeForward.idx()] = KeyPair::single(0x26); // Up
            keys[Action::NudgeBack.idx()] = KeyPair::single(0x28); // Down
            keys[Action::NudgeDown.idx()] = KeyPair::single(0x23); // End
            keys[Action::NudgeUp.idx()] = KeyPair::single(0x24); // Home
            keys[Action::NudgeRotLeft.idx()] = KeyPair::single(0xBC); // Comma (,)
            keys[Action::NudgeRotRight.idx()] = KeyPair::single(0xBE); // Period (.)
            keys[Action::NudgeReset.idx()] = KeyPair::single(0xBF); // Slash (/)
        }

        let effective = if preset == Preset::Custom { Preset::Default } else { preset };
        Self {
            preset: effective,
            controller_swap_modifiers: false,
            keys,
            pad: Self::pad_defaults(false),
        }
    }

    pub fn pad_defaults(swapped: bool) -> [PadBind; PadAction::ALL.len()] {
        let act = if swapped { gamepad::BTN_RB } else { gamepad::BTN_LB };
        let mv = if swapped { gamepad::BTN_LB } else { gamepad::BTN_RB };
        let mut pad = [PadBind::NONE; PadAction::ALL.len()];
        pad[PadAction::SpendTime.idx()] = PadBind::NONE; // Uses GTA 6 native [Y] CUiPrompt unless customized
        pad[PadAction::SendHome.idx()] = PadBind::NONE; // Uses GTA 6 native [X] CUiPrompt unless customized
        pad[PadAction::OpenModal.idx()] = PadBind::NONE;
        pad[PadAction::QuickStart.idx()] = PadBind::combo(act, gamepad::BTN_DPAD_UP);
        pad[PadAction::EndScene.idx()] = PadBind::combo(act, gamepad::BTN_B);
        pad[PadAction::NextStage.idx()] = PadBind::combo(act, gamepad::BTN_DPAD_RIGHT);
        pad[PadAction::PrevStage.idx()] = PadBind::combo(act, gamepad::BTN_DPAD_LEFT);
        pad[PadAction::NextPack.idx()] = PadBind::combo(act, gamepad::BTN_X);
        pad[PadAction::SpeedUp.idx()] = PadBind::combo(act, gamepad::BTN_DPAD_UP);
        pad[PadAction::SpeedDown.idx()] = PadBind::combo(act, gamepad::BTN_DPAD_DOWN);
        pad[PadAction::CycleCamera.idx()] = PadBind::combo(act, mv);
        pad[PadAction::CycleOutfit.idx()] = PadBind::combo(act, gamepad::BTN_Y);
        pad[PadAction::MoveMod.idx()] = PadBind::single(mv);
        pad[PadAction::ResetPos.idx()] = PadBind::combo(mv, gamepad::BTN_LTHUMB);
        pad[PadAction::ErectUp.idx()] = PadBind::NONE;
        pad[PadAction::ErectDown.idx()] = PadBind::NONE;
        pad
    }

    pub fn detect_pad_preset(&self) -> &'static str {
        if self.pad == Self::pad_defaults(false) {
            "standard"
        } else if self.pad == Self::pad_defaults(true) {
            "swapped"
        } else {
            "custom"
        }
    }

    pub fn detect_preset(&self) -> Preset {
        for p in [Preset::Default, Preset::Tkl, Preset::VodkaSafe, Preset::VodkaTkl] {
            if Self::for_preset(p).keys == self.keys {
                return p;
            }
        }
        Preset::Custom
    }

    #[inline]
    pub fn get(&self, action: Action) -> KeyPair {
        self.keys[action.idx()]
    }

    #[inline]
    pub fn get_pad(&self, action: PadAction) -> PadBind {
        self.pad[action.idx()]
    }

    /// Mask of controller hold-to-move modifier (`RB` by default, or whatever `pad_move_mod` is bound to).
    #[inline]
    pub fn move_mod_mask(&self) -> u32 {
        let b = self.pad[PadAction::MoveMod.idx()];
        b.modifier | b.button
    }

    /// Mask of controller modifiers used by crib hangout prompts (`SpendTime` / `SendHome`).
    #[inline]
    pub fn crib_used_pad_modifiers(&self) -> u32 {
        self.pad[PadAction::SpendTime.idx()].modifier | self.pad[PadAction::SendHome.idx()].modifier
    }

    /// Mask of controller modifiers used by active-scene actions (plus hold-to-move modifier).
    #[inline]
    pub fn scene_used_pad_modifiers(&self) -> u32 {
        let mut m = self.move_mod_mask();
        for &a in &[
            PadAction::EndScene,
            PadAction::NextStage,
            PadAction::PrevStage,
            PadAction::NextPack,
            PadAction::SpeedUp,
            PadAction::SpeedDown,
            PadAction::CycleCamera,
            PadAction::CycleOutfit,
            PadAction::ResetPos,
            PadAction::ErectUp,
            PadAction::ErectDown,
        ] {
            m |= self.pad[a.idx()].modifier;
        }
        m
    }

    /// Mask of controller modifiers used by out-of-scene hotkeys (`OpenModal` / `QuickStart` / crib).
    #[inline]
    pub fn freeroam_used_pad_modifiers(&self) -> u32 {
        self.crib_used_pad_modifiers()
            | self.pad[PadAction::OpenModal.idx()].modifier
            | self.pad[PadAction::QuickStart.idx()].modifier
    }

    /// Mask of any active-scene action modifier held (used to avoid colliding orbit camera with scene combos).
    #[inline]
    pub fn any_action_mod_held(&self, pad: &gamepad::PadState) -> bool {
        pad.any_held(self.scene_used_pad_modifiers())
    }

    pub fn to_ini(&self) -> String {
        let mut s = String::from(
            "; VISF (VI Sex Framework) Keybinds (Keyboard + Controller) — edit here, in Pause Menu > Mod Settings > Intimacy, or in BBC Mod Manager.\r\n\
             ; Changes hot-reload automatically in-game (~1.5s).\r\n\
             ; Keyboard names: F1..F12, Backspace, Tab, Enter, Space, Insert, Delete, Home, End, PageUp, PageDown,\r\n\
             ; Left, Right, Up, Down, A..Z, 0..9, Numpad0..Numpad9, NumpadDiv, NumpadMul, NumpadAdd, NumpadSub,\r\n\
             ; LeftBracket, RightBracket, Plus, Minus, Semicolon, Quote, Comma, Period, Slash, Backslash, Tilde, None.\r\n\
             ; Controller names: A, B, X, Y, LB, RB, LT, RT, L3, R3, DpadUp, DpadDown, DpadLeft, DpadRight, Start, Back, None.\r\n\
             ; Combos use '+' (e.g. pad_end_scene = LB+B). PlayStation names (L1/R1/L2/R2/Cross/Circle/Square/Triangle) also parse.\r\n\r\n",
        );
        s.push_str(&format!("preset = {}\r\n", self.detect_preset().id()));
        s.push_str(&format!(
            "controller_swap_modifiers = {}\r\n\r\n",
            u8::from(self.controller_swap_modifiers)
        ));
        for &a in Action::ALL {
            s.push_str(&format!("{} = {}\r\n", a.ini_key(), self.keys[a.idx()].format_ini()));
        }
        s.push_str("\r\n; Controller bindings\r\n");
        for &pa in PadAction::ALL {
            s.push_str(&format!("{} = {}\r\n", pa.ini_key(), self.pad[pa.idx()].format_ini()));
        }
        s
    }

    pub fn parse_ini(text: &str) -> Self {
        let mut preset_hint = Preset::Default;
        let mut swap_mod = false;
        let mut overrides: Vec<(Action, KeyPair)> = Vec::new();
        let mut pad_overrides: Vec<(PadAction, PadBind)> = Vec::new();

        for raw_line in text.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else { continue };
            let k = k.trim();
            let v = v.trim();
            if k.eq_ignore_ascii_case("preset") {
                if let Some(p) = Preset::from_id(v) {
                    preset_hint = p;
                }
            } else if k.eq_ignore_ascii_case("controller_swap_modifiers") {
                swap_mod = v == "1" || v.eq_ignore_ascii_case("true") || v.eq_ignore_ascii_case("on");
            } else if let Some(pa) = PadAction::from_ini_key(k)
                && let Some(pb) = PadBind::parse_ini(v)
            {
                pad_overrides.push((pa, pb));
            } else if let Some(act) = Action::from_ini_key(k)
                && let Some(kp) = KeyPair::parse_ini(v)
            {
                overrides.push((act, kp));
            }
        }

        let mut b = Self::for_preset(preset_hint);
        b.controller_swap_modifiers = swap_mod;
        b.pad = Self::pad_defaults(swap_mod);
        for (act, kp) in overrides {
            b.keys[act.idx()] = kp;
        }
        for (pa, pb) in pad_overrides {
            b.pad[pa.idx()] = pb;
        }
        b.preset = b.detect_preset();
        if b.detect_pad_preset() == "swapped" {
            b.controller_swap_modifiers = true;
        } else if b.detect_pad_preset() == "standard" {
            b.controller_swap_modifiers = false;
        }
        b
    }
}

struct State {
    bindings: Bindings,
    last_check: Instant,
    last_mtime: Option<SystemTime>,
    initialized: bool,
}

static STATE: OnceLock<Mutex<State>> = OnceLock::new();

fn state() -> &'static Mutex<State> {
    STATE.get_or_init(|| {
        Mutex::new(State {
            bindings: Bindings::for_preset(Preset::Default),
            last_check: Instant::now(),
            last_mtime: None,
            initialized: false,
        })
    })
}

pub fn ini_path() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("BBC_INTIMACY_KEYS_INI").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(p));
    }
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    let root = if dir.file_name().is_some_and(|n| n.eq_ignore_ascii_case("bin")) {
        dir.parent().unwrap_or(dir)
    } else {
        dir
    };
    Some(root.join("intimacy-keys.ini"))
}

fn write_ini_atomic(path: &Path, text: &str) -> Result<(), std::io::Error> {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let mut tmp = path.as_os_str().to_os_string();
    tmp.push(".tmp");
    let tmp_path = PathBuf::from(tmp);
    fs::write(&tmp_path, text)?;
    if fs::rename(&tmp_path, path).is_err() {
        fs::write(path, text)?;
        let _ = fs::remove_file(&tmp_path);
    }
    Ok(())
}

/// Loads `intimacy-keys.ini` on startup (creating it with defaults if missing).
pub fn init() {
    let Ok(mut g) = state().lock() else { return };
    if g.initialized {
        return;
    }
    g.initialized = true;
    g.last_check = Instant::now();
    let Some(path) = ini_path() else { return };
    if let Ok(text) = fs::read_to_string(&path) {
        g.bindings = Bindings::parse_ini(&text);
        g.last_mtime = fs::metadata(&path).and_then(|m| m.modified()).ok();
        tracing::info!(
            "intimacy: loaded keybinds from {} (preset={}, swap_mod={})",
            path.display(),
            g.bindings.preset.id(),
            g.bindings.controller_swap_modifiers
        );
    } else {
        // Default cleanly: auto-pick VODKA-Safe when running inside `vodka.exe` so F7/F10 don't collide!
        let running_vodka = std::env::current_exe()
            .ok()
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().eq_ignore_ascii_case("vodka.exe")))
            .unwrap_or(false);
        let initial_preset = if running_vodka { Preset::VodkaSafe } else { Preset::Default };
        g.bindings = Bindings::for_preset(initial_preset);
        let text = g.bindings.to_ini();
        if write_ini_atomic(&path, &text).is_ok() {
            g.last_mtime = fs::metadata(&path).and_then(|m| m.modified()).ok();
            tracing::info!(
                "intimacy: wrote default keybinds ({}) to {}",
                initial_preset.id(),
                path.display()
            );
        }
    }
}

/// Returns a snapshot of the active keybinds, hot-reloading `intimacy-keys.ini` if modified on disk.
pub fn current() -> Bindings {
    let Ok(mut g) = state().lock() else {
        return Bindings::for_preset(Preset::Default);
    };
    if !g.initialized {
        drop(g);
        init();
        return state()
            .lock()
            .map(|s| s.bindings.clone())
            .unwrap_or_else(|_| Bindings::for_preset(Preset::Default));
    }
    if g.last_check.elapsed().as_millis() >= 1500 {
        g.last_check = Instant::now();
        if let Some(path) = ini_path()
            && let Ok(mtime) = fs::metadata(&path).and_then(|m| m.modified())
            && g.last_mtime != Some(mtime)
            && let Ok(text) = fs::read_to_string(&path)
        {
            g.bindings = Bindings::parse_ini(&text);
            g.last_mtime = Some(mtime);
            tracing::info!(
                "intimacy: hot-reloaded keybinds from {} (preset={}, swap_mod={})",
                path.display(),
                g.bindings.preset.id(),
                g.bindings.controller_swap_modifiers
            );
        }
    }
    g.bindings.clone()
}

fn save_locked(g: &mut State) {
    g.bindings.preset = g.bindings.detect_preset();
    if let Some(path) = ini_path() {
        let text = g.bindings.to_ini();
        if write_ini_atomic(&path, &text).is_ok() {
            g.last_mtime = fs::metadata(&path).and_then(|m| m.modified()).ok();
        }
    }
}

pub fn apply_preset(preset: Preset) {
    if preset == Preset::Custom {
        return;
    }
    let Ok(mut g) = state().lock() else { return };
    let swap = g.bindings.controller_swap_modifiers;
    let pad = g.bindings.pad;
    g.bindings = Bindings::for_preset(preset);
    g.bindings.controller_swap_modifiers = swap;
    g.bindings.pad = pad;
    save_locked(&mut g);
    tracing::info!("intimacy: keybind preset -> {}", preset.label());
}

pub fn set_action_keys(action: Action, pair: KeyPair) {
    let Ok(mut g) = state().lock() else { return };
    g.bindings.keys[action.idx()] = pair;
    save_locked(&mut g);
    tracing::info!("intimacy: keybind {} -> {}", action.ini_key(), pair.format_ini());
}

pub fn set_pad_bind(action: PadAction, bind: PadBind) {
    let Ok(mut g) = state().lock() else { return };
    g.bindings.pad[action.idx()] = bind;
    let pp = g.bindings.detect_pad_preset();
    if pp == "swapped" {
        g.bindings.controller_swap_modifiers = true;
    } else if pp == "standard" {
        g.bindings.controller_swap_modifiers = false;
    }
    save_locked(&mut g);
    tracing::info!("intimacy: controller bind {} -> {}", action.ini_key(), bind.format_ini());
}

pub fn set_controller_swap(swap: bool) {
    let Ok(mut g) = state().lock() else { return };
    g.bindings.controller_swap_modifiers = swap;
    g.bindings.pad = Bindings::pad_defaults(swap);
    save_locked(&mut g);
    tracing::info!("intimacy: controller preset -> {}", if swap { "swapped" } else { "standard" });
}

/// Curated candidate bindings for native Pause Menu > Mod Settings > Intimacy choice rows.
pub fn choice_options_for(action: Action) -> &'static [KeyPair] {
    const QUICK_START: &[KeyPair] = &[
        KeyPair::single(0x77), // F8
        KeyPair::single(0x74), // F5
        KeyPair::single(0x73), // F4
        KeyPair::single(0x7A), // F11
        KeyPair::single(0x7B), // F12
        KeyPair::single(0x2D), // Insert
        KeyPair::single(0x24), // Home
        KeyPair::single(0x23), // End
        KeyPair::NONE,
    ];
    const END_SCENE: &[KeyPair] = &[
        KeyPair::dual(0x08, 0x79), // Backspace, F10
        KeyPair::single(0x08),     // Backspace
        KeyPair::single(0x79),     // F10
        KeyPair::single(0x2E),     // Delete
        KeyPair::single(0x23),     // End
        KeyPair::single(0x7A),     // F11
        KeyPair::single(0x7B),     // F12
    ];
    const OPEN_MODAL: &[KeyPair] = &[
        KeyPair::single(0x76), // F7
        KeyPair::single(0x74), // F5
        KeyPair::single(0x7A), // F11
        KeyPair::single(0x7B), // F12
        KeyPair::single(0x2D), // Insert
        KeyPair::NONE,
    ];
    const CYCLE_CAMERA: &[KeyPair] = &[
        KeyPair::single(0x75), // F6
        KeyPair::single(0x74), // F5
        KeyPair::single(0x7A), // F11
        KeyPair::single(0x7B), // F12
        KeyPair::single(b'C' as i32),
        KeyPair::single(b'V' as i32),
        KeyPair::single(0x09), // Tab
        KeyPair::NONE,
    ];
    const CYCLE_OUTFIT: &[KeyPair] = &[
        KeyPair::single(0x78), // F9
        KeyPair::single(0x74), // F5
        KeyPair::single(0x7A), // F11
        KeyPair::single(0x7B), // F12
        KeyPair::single(b'U' as i32),
        KeyPair::NONE,
    ];
    const NEXT_PACK: &[KeyPair] = &[
        KeyPair::NONE,
        KeyPair::single(0x09), // Tab
        KeyPair::single(0x7A), // F11
        KeyPair::single(0x7B), // F12
        KeyPair::single(0xDC), // Backslash
        KeyPair::single(0x2D), // Insert
        KeyPair::single(0x2E), // Delete
    ];
    const SPEND_TIME: &[KeyPair] = &[
        KeyPair::NONE,
        KeyPair::single(b'E' as i32),
        KeyPair::single(b'T' as i32),
        KeyPair::single(b'F' as i32),
        KeyPair::single(b'Y' as i32),
        KeyPair::single(0x74), // F5
        KeyPair::single(0x7A), // F11
        KeyPair::single(0x0D), // Enter
    ];
    const SEND_HOME: &[KeyPair] = &[
        KeyPair::NONE,
        KeyPair::single(b'G' as i32),
        KeyPair::single(b'H' as i32),
        KeyPair::single(b'X' as i32),
        KeyPair::single(0x2E), // Delete
        KeyPair::single(0x08), // Backspace
        KeyPair::single(0x7B), // F12
        KeyPair::single(0x23), // End
    ];
    const NEXT_STAGE: &[KeyPair] = &[
        KeyPair::dual(0xDD, 0x21), // RightBracket, PageUp
        KeyPair::single(0xDD),     // RightBracket (])
        KeyPair::single(0x21),     // PageUp
        KeyPair::single(0x27),     // Right
        KeyPair::single(b'E' as i32),
        KeyPair::single(0xBE),     // Period (.)
        KeyPair::NONE,
    ];
    const PREV_STAGE: &[KeyPair] = &[
        KeyPair::dual(0xDB, 0x22), // LeftBracket, PageDown
        KeyPair::single(0xDB),     // LeftBracket ([)
        KeyPair::single(0x22),     // PageDown
        KeyPair::single(0x25),     // Left
        KeyPair::single(b'Q' as i32),
        KeyPair::single(0xBC),     // Comma (,)
        KeyPair::NONE,
    ];
    const SPEED_UP: &[KeyPair] = &[
        KeyPair::dual(0xBB, 0x6B), // Plus, NumpadAdd
        KeyPair::single(0xBB),     // Plus (=)
        KeyPair::single(0x6B),     // NumpadAdd
        KeyPair::single(0x26),     // Up
        KeyPair::single(0x21),     // PageUp
        KeyPair::single(0xDD),     // RightBracket
        KeyPair::NONE,
    ];
    const SPEED_DOWN: &[KeyPair] = &[
        KeyPair::dual(0xBD, 0x6D), // Minus, NumpadSub
        KeyPair::single(0xBD),     // Minus (-)
        KeyPair::single(0x6D),     // NumpadSub
        KeyPair::single(0x28),     // Down
        KeyPair::single(0x22),     // PageDown
        KeyPair::single(0xDB),     // LeftBracket
        KeyPair::NONE,
    ];
    const NONE_ONLY: &[KeyPair] = &[KeyPair::NONE];

    match action {
        Action::QuickStart => QUICK_START,
        Action::EndScene => END_SCENE,
        Action::OpenModal => OPEN_MODAL,
        Action::CycleCamera => CYCLE_CAMERA,
        Action::CycleOutfit => CYCLE_OUTFIT,
        Action::NextPack => NEXT_PACK,
        Action::SpendTime => SPEND_TIME,
        Action::SendHome => SEND_HOME,
        Action::NextStage => NEXT_STAGE,
        Action::PrevStage => PREV_STAGE,
        Action::SpeedUp => SPEED_UP,
        Action::SpeedDown => SPEED_DOWN,
        _ => NONE_ONLY,
    }
}

pub fn choice_values(action: Action) -> Vec<String> {
    let opts = choice_options_for(action);
    let cur = current().get(action);
    let is_prompt_action = matches!(action, Action::SpendTime | Action::SendHome);
    let fmt = |kp: KeyPair| {
        if is_prompt_action && kp == KeyPair::NONE {
            "Game Prompt (Default)".to_owned()
        } else {
            kp.format_ini()
        }
    };
    let mut vals: Vec<String> = opts.iter().map(|&kp| fmt(kp)).collect();
    if !opts.contains(&cur) {
        vals.push(format!("Custom ({})", cur.format_ini()));
    }
    vals
}

pub fn choice_get(action: Action) -> usize {
    let opts = choice_options_for(action);
    let cur = current().get(action);
    opts.iter().position(|&kp| kp == cur).unwrap_or(opts.len())
}

pub fn choice_set(action: Action, idx: usize) {
    let opts = choice_options_for(action);
    if let Some(&kp) = opts.get(idx) {
        set_action_keys(action, kp);
    }
}

/// Curated candidate controller bindings for Pause Menu > Mod Settings > Intimacy choice rows.
pub fn pad_choice_options_for(action: PadAction) -> &'static [PadBind] {
    use gamepad::*;
    const SPEND_TIME: &[PadBind] = &[
        PadBind::NONE,
        PadBind::single(BTN_Y),
        PadBind::combo(BTN_LB, BTN_Y),
        PadBind::combo(BTN_RB, BTN_Y),
        PadBind::combo(BTN_LT, BTN_Y),
        PadBind::combo(BTN_RT, BTN_Y),
        PadBind::combo(BTN_LB, BTN_A),
        PadBind::combo(BTN_RB, BTN_A),
        PadBind::combo(BTN_LTHUMB, BTN_Y),
        PadBind::combo(BTN_LB, BTN_RTHUMB),
        PadBind::single(BTN_RTHUMB),
    ];
    const SEND_HOME: &[PadBind] = &[
        PadBind::NONE,
        PadBind::single(BTN_X),
        PadBind::single(BTN_Y),
        PadBind::combo(BTN_LB, BTN_X),
        PadBind::combo(BTN_RB, BTN_X),
        PadBind::combo(BTN_LT, BTN_X),
        PadBind::combo(BTN_RT, BTN_X),
        PadBind::combo(BTN_LTHUMB, BTN_X),
        PadBind::combo(BTN_LB, BTN_BACK),
        PadBind::combo(BTN_RB, BTN_BACK),
        PadBind::combo(BTN_LB, BTN_B),
    ];
    const OPEN_MODAL: &[PadBind] = &[
        PadBind::NONE,
        PadBind::combo(BTN_LB, BTN_A),
        PadBind::combo(BTN_RB, BTN_A),
        PadBind::combo(BTN_LT, BTN_A),
        PadBind::combo(BTN_LB, BTN_BACK),
        PadBind::combo(BTN_LB, BTN_LTHUMB),
        PadBind::combo(BTN_RB, BTN_LTHUMB),
    ];
    const QUICK_START: &[PadBind] = &[
        PadBind::combo(BTN_LB, BTN_DPAD_UP),
        PadBind::combo(BTN_RB, BTN_DPAD_UP),
        PadBind::combo(BTN_LT, BTN_DPAD_UP),
        PadBind::combo(BTN_LB, BTN_RTHUMB),
        PadBind::combo(BTN_RB, BTN_RTHUMB),
        PadBind::combo(BTN_LB, BTN_A),
        PadBind::NONE,
    ];
    const END_SCENE: &[PadBind] = &[
        PadBind::combo(BTN_LB, BTN_B),
        PadBind::combo(BTN_RB, BTN_B),
        PadBind::combo(BTN_LT, BTN_B),
        PadBind::combo(BTN_LB, BTN_BACK),
        PadBind::combo(BTN_RB, BTN_BACK),
        PadBind::single(BTN_B),
    ];
    const CYCLE_CAMERA: &[PadBind] = &[
        PadBind::combo(BTN_LB, BTN_RB),
        PadBind::combo(BTN_RB, BTN_LB),
        PadBind::combo(BTN_LB, BTN_RTHUMB),
        PadBind::combo(BTN_RB, BTN_RTHUMB),
        PadBind::single(BTN_RTHUMB),
        PadBind::NONE,
    ];
    const CYCLE_OUTFIT: &[PadBind] = &[
        PadBind::combo(BTN_LB, BTN_Y),
        PadBind::combo(BTN_RB, BTN_Y),
        PadBind::combo(BTN_LB, BTN_A),
        PadBind::combo(BTN_RB, BTN_A),
        PadBind::NONE,
    ];
    const NEXT_PACK: &[PadBind] = &[
        PadBind::combo(BTN_LB, BTN_X),
        PadBind::combo(BTN_RB, BTN_X),
        PadBind::combo(BTN_LB, BTN_LTHUMB),
        PadBind::combo(BTN_RB, BTN_LTHUMB),
        PadBind::NONE,
    ];
    const MOVE_MOD: &[PadBind] = &[
        PadBind::single(BTN_RB),
        PadBind::single(BTN_LB),
        PadBind::single(BTN_LT),
        PadBind::single(BTN_RT),
        PadBind::NONE,
    ];
    const NEXT_STAGE: &[PadBind] = &[
        PadBind::combo(BTN_LB, BTN_DPAD_RIGHT),
        PadBind::combo(BTN_RB, BTN_DPAD_RIGHT),
        PadBind::single(BTN_DPAD_RIGHT),
        PadBind::combo(BTN_LB, BTN_A),
        PadBind::combo(BTN_RB, BTN_A),
        PadBind::NONE,
    ];
    const PREV_STAGE: &[PadBind] = &[
        PadBind::combo(BTN_LB, BTN_DPAD_LEFT),
        PadBind::combo(BTN_RB, BTN_DPAD_LEFT),
        PadBind::single(BTN_DPAD_LEFT),
        PadBind::combo(BTN_LB, BTN_X),
        PadBind::combo(BTN_RB, BTN_X),
        PadBind::NONE,
    ];
    const SPEED_UP: &[PadBind] = &[
        PadBind::combo(BTN_LB, BTN_DPAD_UP),
        PadBind::combo(BTN_RB, BTN_DPAD_UP),
        PadBind::single(BTN_DPAD_UP),
        PadBind::combo(BTN_LB, BTN_RT),
        PadBind::combo(BTN_RB, BTN_RT),
        PadBind::NONE,
    ];
    const SPEED_DOWN: &[PadBind] = &[
        PadBind::combo(BTN_LB, BTN_DPAD_DOWN),
        PadBind::combo(BTN_RB, BTN_DPAD_DOWN),
        PadBind::single(BTN_DPAD_DOWN),
        PadBind::combo(BTN_LB, BTN_LT),
        PadBind::combo(BTN_RB, BTN_LT),
        PadBind::NONE,
    ];
    const NONE_ONLY: &[PadBind] = &[PadBind::NONE];

    match action {
        PadAction::SpendTime => SPEND_TIME,
        PadAction::SendHome => SEND_HOME,
        PadAction::OpenModal => OPEN_MODAL,
        PadAction::QuickStart => QUICK_START,
        PadAction::EndScene => END_SCENE,
        PadAction::NextStage => NEXT_STAGE,
        PadAction::PrevStage => PREV_STAGE,
        PadAction::SpeedUp => SPEED_UP,
        PadAction::SpeedDown => SPEED_DOWN,
        PadAction::CycleCamera => CYCLE_CAMERA,
        PadAction::CycleOutfit => CYCLE_OUTFIT,
        PadAction::NextPack => NEXT_PACK,
        PadAction::MoveMod => MOVE_MOD,
        _ => NONE_ONLY,
    }
}

pub fn pad_choice_values(action: PadAction) -> Vec<String> {
    let opts = pad_choice_options_for(action);
    let cur = current().get_pad(action);
    let is_prompt_action = matches!(action, PadAction::SpendTime | PadAction::SendHome);
    let fmt = |pb: PadBind| {
        if is_prompt_action && pb == PadBind::NONE {
            "Game Prompt (Default)".to_owned()
        } else {
            pb.format_ini()
        }
    };
    let mut vals: Vec<String> = opts.iter().map(|&pb| fmt(pb)).collect();
    if !opts.contains(&cur) {
        vals.push(format!("Custom ({})", cur.format_ini()));
    }
    vals
}

pub fn pad_choice_get(action: PadAction) -> usize {
    let opts = pad_choice_options_for(action);
    let cur = current().get_pad(action);
    opts.iter().position(|&pb| pb == cur).unwrap_or(opts.len())
}

pub fn pad_choice_set(action: PadAction, idx: usize) {
    let opts = pad_choice_options_for(action);
    if let Some(&pb) = opts.get(idx) {
        set_pad_bind(action, pb);
    }
}

// ---------------------------------------------------------------------------------------------
// XInput Controller Button <-> Human Name Conversion

const NAMED_PAD_BTNS: &[(&str, u32)] = &[
    ("None", 0),
    ("A", gamepad::BTN_A),
    ("B", gamepad::BTN_B),
    ("X", gamepad::BTN_X),
    ("Y", gamepad::BTN_Y),
    ("LB", gamepad::BTN_LB),
    ("RB", gamepad::BTN_RB),
    ("LT", gamepad::BTN_LT),
    ("RT", gamepad::BTN_RT),
    ("L3", gamepad::BTN_LTHUMB),
    ("R3", gamepad::BTN_RTHUMB),
    ("DpadUp", gamepad::BTN_DPAD_UP),
    ("DpadDown", gamepad::BTN_DPAD_DOWN),
    ("DpadLeft", gamepad::BTN_DPAD_LEFT),
    ("DpadRight", gamepad::BTN_DPAD_RIGHT),
    ("Start", gamepad::BTN_START),
    ("Back", gamepad::BTN_BACK),
];

pub fn pad_btn_to_name(mask: u32) -> &'static str {
    for &(name, code) in NAMED_PAD_BTNS {
        if code == mask {
            return name;
        }
    }
    "None"
}

pub fn name_to_pad_btn(name: &str) -> Option<u32> {
    let t = name.trim();
    if t.is_empty() {
        return None;
    }
    for &(n, code) in NAMED_PAD_BTNS {
        if n.eq_ignore_ascii_case(t) {
            return Some(code);
        }
    }
    match t.to_ascii_lowercase().as_str() {
        "cross" => Some(gamepad::BTN_A),
        "circle" => Some(gamepad::BTN_B),
        "square" => Some(gamepad::BTN_X),
        "triangle" => Some(gamepad::BTN_Y),
        "l1" | "leftbumper" | "leftshoulder" => Some(gamepad::BTN_LB),
        "r1" | "rightbumper" | "rightshoulder" => Some(gamepad::BTN_RB),
        "l2" | "lefttrigger" => Some(gamepad::BTN_LT),
        "r2" | "righttrigger" => Some(gamepad::BTN_RT),
        "ls" | "lthumb" | "leftstick" => Some(gamepad::BTN_LTHUMB),
        "rs" | "rthumb" | "rightstick" => Some(gamepad::BTN_RTHUMB),
        "up" | "dpad_up" => Some(gamepad::BTN_DPAD_UP),
        "down" | "dpad_down" => Some(gamepad::BTN_DPAD_DOWN),
        "left" | "dpad_left" => Some(gamepad::BTN_DPAD_LEFT),
        "right" | "dpad_right" => Some(gamepad::BTN_DPAD_RIGHT),
        "options" | "menu" => Some(gamepad::BTN_START),
        "view" | "select" | "share" | "touchpad" => Some(gamepad::BTN_BACK),
        _ => None,
    }
}

// ---------------------------------------------------------------------------------------------
// Win32 Virtual-Key <-> Human Name Conversion

const NAMED_VKS: &[(&str, i32)] = &[
    ("None", 0),
    ("Backspace", 0x08),
    ("Tab", 0x09),
    ("Enter", 0x0D),
    ("Space", 0x20),
    ("PageUp", 0x21),
    ("PageDown", 0x22),
    ("End", 0x23),
    ("Home", 0x24),
    ("Left", 0x25),
    ("Up", 0x26),
    ("Right", 0x27),
    ("Down", 0x28),
    ("Insert", 0x2D),
    ("Delete", 0x2E),
    ("Numpad0", 0x60),
    ("Numpad1", 0x61),
    ("Numpad2", 0x62),
    ("Numpad3", 0x63),
    ("Numpad4", 0x64),
    ("Numpad5", 0x65),
    ("Numpad6", 0x66),
    ("Numpad7", 0x67),
    ("Numpad8", 0x68),
    ("Numpad9", 0x69),
    ("NumpadMul", 0x6A),
    ("NumpadAdd", 0x6B),
    ("NumpadSub", 0x6D),
    ("NumpadDec", 0x6E),
    ("NumpadDiv", 0x6F),
    ("F1", 0x70),
    ("F2", 0x71),
    ("F3", 0x72),
    ("F4", 0x73),
    ("F5", 0x74),
    ("F6", 0x75),
    ("F7", 0x76),
    ("F8", 0x77),
    ("F9", 0x78),
    ("F10", 0x79),
    ("F11", 0x7A),
    ("F12", 0x7B),
    ("Semicolon", 0xBA),
    ("Plus", 0xBB),
    ("Comma", 0xBC),
    ("Minus", 0xBD),
    ("Period", 0xBE),
    ("Slash", 0xBF),
    ("Tilde", 0xC0),
    ("LeftBracket", 0xDB),
    ("Backslash", 0xDC),
    ("RightBracket", 0xDD),
    ("Quote", 0xDE),
];

pub fn vk_to_name(vk: i32) -> String {
    for &(name, code) in NAMED_VKS {
        if code == vk {
            return name.to_owned();
        }
    }
    if (b'A' as i32..=b'Z' as i32).contains(&vk) || (b'0' as i32..=b'9' as i32).contains(&vk) {
        return ((vk as u8) as char).to_string();
    }
    format!("0x{vk:02X}")
}

pub fn name_to_vk(name: &str) -> Option<i32> {
    let t = name.trim();
    if t.is_empty() {
        return None;
    }
    for &(n, code) in NAMED_VKS {
        if n.eq_ignore_ascii_case(t) {
            return Some(code);
        }
    }
    // Common friendly aliases
    let low = t.to_ascii_lowercase();
    match low.as_str() {
        "bksp" | "back" => return Some(0x08),
        "pgup" => return Some(0x21),
        "pgdn" | "pgdown" => return Some(0x22),
        "ins" => return Some(0x2D),
        "del" => return Some(0x2E),
        "arrowleft" => return Some(0x25),
        "arrowup" => return Some(0x26),
        "arrowright" => return Some(0x27),
        "arrowdown" => return Some(0x28),
        "[" | "bracketleft" => return Some(0xDB),
        "]" | "bracketright" => return Some(0xDD),
        "=" | "+" | "equal" => return Some(0xBB),
        "-" | "dash" => return Some(0xBD),
        ";" => return Some(0xBA),
        "'" => return Some(0xDE),
        "," => return Some(0xBC),
        "." => return Some(0xBE),
        "/" => return Some(0xBF),
        "\\" => return Some(0xDC),
        "`" | "~" | "backquote" => return Some(0xC0),
        "numpad*" | "multiply" => return Some(0x6A),
        "numpad/" | "divide" => return Some(0x6F),
        "numpad+" | "add" => return Some(0x6B),
        "numpad-" | "subtract" => return Some(0x6D),
        _ => {}
    }
    if t.len() == 1 {
        let ch = t.as_bytes()[0].to_ascii_uppercase();
        if ch.is_ascii_uppercase() || ch.is_ascii_digit() {
            return Some(ch as i32);
        }
    }
    if let Some(hex) = low.strip_prefix("0x")
        && let Ok(v) = i32::from_str_radix(hex, 16)
        && (0..=0xFE).contains(&v)
    {
        return Some(v);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_round_trip_through_ini_and_detect_custom() {
        for p in [Preset::Default, Preset::Tkl, Preset::VodkaSafe, Preset::VodkaTkl] {
            let b = Bindings::for_preset(p);
            assert_eq!(b.detect_preset(), p);
            let ini = b.to_ini();
            let parsed = Bindings::parse_ini(&ini);
            assert_eq!(parsed, b, "preset {p:?} failed roundtrip");
        }

        // TKL preset has zero Numpad keys.
        let tkl = Bindings::for_preset(Preset::Tkl);
        for &a in Action::ALL {
            let kp = tkl.get(a);
            assert!(!(0x60..=0x6F).contains(&kp.0), "TKL {a:?} used numpad {}", kp.0);
            assert!(!(0x60..=0x6F).contains(&kp.1), "TKL {a:?} used numpad {}", kp.1);
        }

        // VODKA-Safe preset never binds F7 (0x76) or F10 (0x79).
        let vs = Bindings::for_preset(Preset::VodkaSafe);
        for &a in Action::ALL {
            let kp = vs.get(a);
            assert!(kp.0 != 0x76 && kp.1 != 0x76, "VODKA-Safe bound F7 on {a:?}");
            assert!(kp.0 != 0x79 && kp.1 != 0x79, "VODKA-Safe bound F10 on {a:?}");
        }

        // Custom override switches detected preset to Custom.
        let mut custom = Bindings::for_preset(Preset::Default);
        custom.keys[Action::QuickStart.idx()] = KeyPair::single(0x7A); // F11
        custom.pad[PadAction::EndScene.idx()] = PadBind::combo(gamepad::BTN_RB, gamepad::BTN_BACK);
        custom.pad[PadAction::SpendTime.idx()] = PadBind::combo(gamepad::BTN_LB, gamepad::BTN_Y);
        let parsed = Bindings::parse_ini(&custom.to_ini());
        assert_eq!(parsed.preset, Preset::Custom);
        assert_eq!(parsed.detect_pad_preset(), "custom");
        assert_eq!(parsed.get(Action::QuickStart), KeyPair::single(0x7A));
        assert_eq!(parsed.get_pad(PadAction::EndScene), PadBind::combo(gamepad::BTN_RB, gamepad::BTN_BACK));
        assert_eq!(parsed.get_pad(PadAction::SpendTime), PadBind::combo(gamepad::BTN_LB, gamepad::BTN_Y));
        // PlayStation aliases parse cleanly too.
        assert_eq!(PadBind::parse_ini("L1+Triangle"), Some(PadBind::combo(gamepad::BTN_LB, gamepad::BTN_Y)));
        assert_eq!(PadBind::parse_ini("R2+Circle"), Some(PadBind::combo(gamepad::BTN_RT, gamepad::BTN_B)));
    }

    #[test]
    fn key_name_aliases_and_hex_parse_cleanly() {
        assert_eq!(name_to_vk("F8"), Some(0x77));
        assert_eq!(name_to_vk("backspace"), Some(0x08));
        assert_eq!(name_to_vk("ArrowUp"), Some(0x26));
        assert_eq!(name_to_vk("PgUp"), Some(0x21));
        assert_eq!(name_to_vk("]"), Some(0xDD));
        assert_eq!(name_to_vk("None"), Some(0));
        assert_eq!(name_to_vk("0x7B"), Some(0x7B));
        assert_eq!(KeyPair::parse_ini("Backspace, F10"), Some(KeyPair::dual(0x08, 0x79)));
        assert_eq!(KeyPair::parse_ini("None"), Some(KeyPair::NONE));
    }
}
