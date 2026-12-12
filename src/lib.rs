//! bbc-mods: pause-menu entries with native settings screens, and pick-your-own gameplay mods.
//!
//! Every module is opt-in: nothing happens unless the host calls its `install`. Gameplay mods are
//! separate crates in `mods/`. See README.md.

pub mod host;
pub mod native_screen;
pub mod pause_entries;
pub mod settings;
pub mod switches;
