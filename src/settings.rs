//! Deprecated: the "PC Port Settings" pause-menu screen has been removed.
//!
//! Kept temporarily as a no-op stub for source compatibility; register mod options under
//! **Mod Settings** via [`crate::switches`] instead.

/// Deprecated: one row for the removed "PC Port Settings" screen.
#[deprecated(note = "PC Port Settings is deprecated; use Mod Settings via bbc_mods::switches instead")]
#[derive(Clone, Debug)]
pub struct SettingsRow {
    pub row: usize,
    pub label: String,
    pub help: String,
    pub values: Vec<String>,
    pub current: usize,
    pub switch: bool,
    pub on_index: usize,
    pub enabled: bool,
}

/// Deprecated: one section for the removed "PC Port Settings" screen.
#[deprecated(note = "PC Port Settings is deprecated; use Mod Settings via bbc_mods::switches instead")]
#[derive(Clone, Debug)]
pub struct SettingsSection {
    pub title: String,
    #[allow(deprecated)]
    pub rows: Vec<SettingsRow>,
}

/// Deprecated: one tab for the removed "PC Port Settings" screen.
#[deprecated(note = "PC Port Settings is deprecated; use Mod Settings via bbc_mods::switches instead")]
#[derive(Clone, Debug)]
pub struct SettingsTab {
    pub title: String,
    #[allow(deprecated)]
    pub sections: Vec<SettingsSection>,
}

/// Deprecated: provider for the removed "PC Port Settings" screen.
#[deprecated(note = "PC Port Settings is deprecated; use Mod Settings via bbc_mods::switches instead")]
#[allow(deprecated)]
#[derive(Clone, Copy)]
pub struct SettingsProvider {
    pub tabs: fn() -> Vec<SettingsTab>,
    pub set: fn(tab: usize, row: usize, to: usize),
}

/// Deprecated no-op: "PC Port Settings" is no longer added to the pause menu.
#[deprecated(note = "PC Port Settings is deprecated; use Mod Settings via bbc_mods::switches instead")]
#[allow(deprecated)]
pub fn set_provider(_provider: SettingsProvider) {}
