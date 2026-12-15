//! 100% Native GTA 6 In-Game Choice Dialog (`FeedsRoot.ModalDialogFeed`, Channel 7).
//!
//! Uses the game's own `modal_dialogue_template` (`11f05000_bin.dat`):
//! - `ModalItemCtor` (`0x14237F610`), `PostModalDialog` (`0x14225CCB0`), `DismissFeedItem` (`0x14225D290`).
//! - Labels served natively through `bbc_mods::pause_entries::set_label` (`0xBEBE_5000..0xBEBE_5004`).
//! - Input handled natively by GTA 6's own `uiScreenHotkeyBehavior` (`AcceptButton`, `OptionButton`,
//!   `BackButton`), which automatically displays Keyboard key caps / Xbox glyphs / PlayStation glyphs
//!   via `larp-game::prompts` and works seamlessly on Keyboard+Mouse AND Controller.
//! - Button events observed cleanly via `UIEventBus::Dispatch` (`0x14224CD60`, channel `0` =
//!   `UI_EVENT_CHANNEL_FEED`, `FeedAccept` / `FeedOption` / `FeedBack`).

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicUsize, Ordering};

use crate::rva::{is_valid_ptr, rd};

pub static ORIG_UI_EVENT_DISPATCH: AtomicUsize = AtomicUsize::new(0);

// Disjoint custom label hashes (`native_screen` 0xBEBE_0xxx, `undress` 1xxx, `radio` 2xxx, `wardrobe` 3xxx-4xxx).
pub const TXT_KITCHEN_TITLE: u32 = 0xBEBE_5000;
pub const TXT_KITCHEN_BODY: u32 = 0xBEBE_5001;
pub const TXT_CHOICE_BIKINI: u32 = 0xBEBE_5002;
pub const TXT_CHOICE_NUDE: u32 = 0xBEBE_5003;
pub const TXT_CHOICE_DECLINE: u32 = 0xBEBE_5004;
pub const TXT_CRIB_BODY: u32 = 0xBEBE_5005;
pub const TXT_ESCORT_TITLE: u32 = 0xBEBE_5006;
pub const TXT_ESCORT_BODY: u32 = 0xBEBE_5007;
pub const TXT_CHOICE_KEEP_OUTFIT: u32 = 0xBEBE_5008;
pub const TXT_CHOICE_KEEP_OUTFITS_MALE: u32 = 0xBEBE_5009;
pub const TXT_STREET_TITLE: u32 = 0xBEBE_500A;
pub const TXT_STREET_BODY: u32 = 0xBEBE_500B;
pub const TXT_STREET_KEEP_OUTFIT: u32 = 0xBEBE_500C;
pub const TXT_STREET_NAKED: u32 = 0xBEBE_500D;
pub const TXT_STREET_DECLINE: u32 = 0xBEBE_500E;

// Verified `UI_EVENT_CHANNEL_FEED` (`channel == 0`) button event hashes (`0x1427E6650`, `0x1428B9857`).
const UI_CHANNEL_FEED: u32 = 0;
const HASH_FEED_ACCEPT: u32 = 0x9840_1679; // joaat("feedaccept") -> AcceptButton (A / Cross / Enter)
const HASH_FEED_OPTION: u32 = 0x13AC_F073; // joaat("feedoption") -> OptionButton (X / Square / X)
const HASH_FEED_BACK: u32 = 0xE925_4527;   // joaat("feedback")   -> BackButton   (B / Circle / Backspace)

const CHOICE_NONE: u8 = 0;
const CHOICE_BIKINI: u8 = 1;
const CHOICE_NUDE: u8 = 2;
const CHOICE_DECLINE: u8 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KitchenChoice {
    Bikini,
    Nude,
    Decline,
}

const MODAL_KIND_CRIB: u8 = 0;
const MODAL_KIND_MISSION: u8 = 1;
const MODAL_KIND_STREET: u8 = 2;

static MODAL_HANDLE: AtomicU32 = AtomicU32::new(0);
static MODAL_PENDING_OPEN: AtomicBool = AtomicBool::new(false);
static MODAL_FROM_MISSION: AtomicBool = AtomicBool::new(false);
static MODAL_KIND: AtomicU8 = AtomicU8::new(MODAL_KIND_CRIB);
static PENDING_CHOICE: AtomicU8 = AtomicU8::new(CHOICE_NONE);

/// Registers all native text labels for the Mandy kitchen choice modal via `bbc-mods`'s text lookup hook.
pub fn register_labels() {
    bbc_mods::pause_entries::set_label(TXT_KITCHEN_TITLE, Some(c"MANDY"));
    bbc_mods::pause_entries::set_label(
        TXT_KITCHEN_BODY,
        Some(c"Mandy opens the cigar box in the kitchen and leans in close. How do you want to spend time with her?"),
    );
    bbc_mods::pause_entries::set_label(
        TXT_CRIB_BODY,
        Some(c"Mandy leans in close at your place. How do you want to spend time with her?"),
    );
    bbc_mods::pause_entries::set_label(TXT_CHOICE_BIKINI, Some(c"Have Sex (Her Bikini)"));
    bbc_mods::pause_entries::set_label(TXT_CHOICE_KEEP_OUTFIT, Some(c"Have Sex (Her Outfit)"));
    bbc_mods::pause_entries::set_label(TXT_CHOICE_KEEP_OUTFITS_MALE, Some(c"Have Sex (Keep Outfits)"));
    bbc_mods::pause_entries::set_label(TXT_CHOICE_NUDE, Some(c"Have Sex (Completely Nude)"));
    bbc_mods::pause_entries::set_label(TXT_CHOICE_DECLINE, Some(c"Not Now"));
    bbc_mods::pause_entries::set_label(TXT_ESCORT_TITLE, Some(c"FAPPAGES"));
    bbc_mods::pause_entries::set_label(
        TXT_ESCORT_BODY,
        Some(c"She leans in close at your place. How do you want to spend time with her?"),
    );
    bbc_mods::pause_entries::set_label(TXT_STREET_TITLE, Some(c"STREET CLIENT"));
    bbc_mods::pause_entries::set_label(
        TXT_STREET_BODY,
        Some(c"The driver rolls down his window and asks what you're offering. Set your rate:"),
    );
    bbc_mods::pause_entries::set_label(TXT_STREET_KEEP_OUTFIT, Some(c"Car Session (Keep Outfit) - $200"));
    bbc_mods::pause_entries::set_label(TXT_STREET_NAKED, Some(c"Car Session (Naked) - $350"));
    bbc_mods::pause_entries::set_label(TXT_STREET_DECLINE, Some(c"Wave Him Off"));
}

/// Maps a `UI_EVENT_CHANNEL_FEED` hash payload to a `KitchenChoice`.
#[inline]
pub(crate) fn map_feed_event_hash(hash: u32) -> Option<KitchenChoice> {
    match hash {
        HASH_FEED_ACCEPT => Some(KitchenChoice::Bikini),
        HASH_FEED_OPTION => Some(KitchenChoice::Nude),
        HASH_FEED_BACK => Some(KitchenChoice::Decline),
        _ => None,
    }
}

/// Returns true if our native kitchen choice modal is currently open or queued to open.
pub fn is_modal_open() -> bool {
    MODAL_HANDLE.load(Ordering::Acquire) != 0 || MODAL_PENDING_OPEN.load(Ordering::Acquire)
}

/// Queues opening GTA 6's native Modal Choice Dialog on the next script-thread pump.
pub fn open_kitchen_choice_modal(from_mission: bool) {
    if is_modal_open() {
        return;
    }
    PENDING_CHOICE.store(CHOICE_NONE, Ordering::Release);
    MODAL_FROM_MISSION.store(from_mission, Ordering::Release);
    MODAL_KIND.store(if from_mission { MODAL_KIND_MISSION } else { MODAL_KIND_CRIB }, Ordering::Release);
    MODAL_PENDING_OPEN.store(true, Ordering::Release);
    crate::undress::request_open_modal(
        TXT_KITCHEN_TITLE,
        TXT_KITCHEN_BODY,
        TXT_CHOICE_BIKINI,
        TXT_CHOICE_NUDE,
        TXT_CHOICE_DECLINE,
    );
    tracing::info!("intimacy: queued native GTA 6 modal choice dialog (from_mission={from_mission})");
}

/// Queues opening GTA 6's native Modal Choice Dialog for any companion safehouse hangout (`from_mission = false`).
pub fn open_companion_crib_choice_modal(display_name: &str, is_mandy: bool, is_male_partner: bool) {
    if is_mandy {
        open_crib_choice_modal();
        return;
    }
    if is_modal_open() {
        return;
    }
    if let Ok(title) = std::ffi::CString::new(display_name.to_uppercase()) {
        bbc_mods::pause_entries::set_label(TXT_ESCORT_TITLE, Some(Box::leak(title.into_boxed_c_str())));
    }
    let pronoun = if is_male_partner { "him" } else { "her" };
    if let Ok(body) = std::ffi::CString::new(format!(
        "{display_name} leans in close at your place. How do you want to spend time with {pronoun}?"
    )) {
        bbc_mods::pause_entries::set_label(TXT_ESCORT_BODY, Some(Box::leak(body.into_boxed_c_str())));
    }
    let accept_lbl = if is_male_partner { TXT_CHOICE_KEEP_OUTFITS_MALE } else { TXT_CHOICE_KEEP_OUTFIT };
    PENDING_CHOICE.store(CHOICE_NONE, Ordering::Release);
    MODAL_FROM_MISSION.store(false, Ordering::Release);
    MODAL_KIND.store(MODAL_KIND_CRIB, Ordering::Release);
    MODAL_PENDING_OPEN.store(true, Ordering::Release);
    crate::undress::request_open_modal(
        TXT_ESCORT_TITLE,
        TXT_ESCORT_BODY,
        accept_lbl,
        TXT_CHOICE_NUDE,
        TXT_CHOICE_DECLINE,
    );
    tracing::info!(
        "intimacy: queued native GTA 6 companion crib modal choice dialog ({display_name}, male={is_male_partner})"
    );
}

/// Queues opening GTA 6's native Modal Choice Dialog for Street Escort client negotiation.
pub fn open_street_escort_modal(keep_outfit_usd: u32, naked_usd: u32) {
    if is_modal_open() {
        return;
    }
    if let Ok(a) = std::ffi::CString::new(format!("Car Session (Keep Outfit) - ${keep_outfit_usd}")) {
        bbc_mods::pause_entries::set_label(TXT_STREET_KEEP_OUTFIT, Some(Box::leak(a.into_boxed_c_str())));
    }
    if let Ok(o) = std::ffi::CString::new(format!("Car Session (Naked) - ${naked_usd}")) {
        bbc_mods::pause_entries::set_label(TXT_STREET_NAKED, Some(Box::leak(o.into_boxed_c_str())));
    }
    PENDING_CHOICE.store(CHOICE_NONE, Ordering::Release);
    MODAL_FROM_MISSION.store(false, Ordering::Release);
    MODAL_KIND.store(MODAL_KIND_STREET, Ordering::Release);
    MODAL_PENDING_OPEN.store(true, Ordering::Release);
    crate::undress::request_open_modal(
        TXT_STREET_TITLE,
        TXT_STREET_BODY,
        TXT_STREET_KEEP_OUTFIT,
        TXT_STREET_NAKED,
        TXT_STREET_DECLINE,
    );
    tracing::info!(
        "intimacy: queued native GTA 6 street escort negotiation modal (${keep_outfit_usd} / ${naked_usd})"
    );
}

/// Queues opening GTA 6's native Modal Choice Dialog for Mandy's safehouse hangout (`from_mission = false`).
pub fn open_crib_choice_modal() {
    if is_modal_open() {
        return;
    }
    PENDING_CHOICE.store(CHOICE_NONE, Ordering::Release);
    MODAL_FROM_MISSION.store(false, Ordering::Release);
    MODAL_KIND.store(MODAL_KIND_CRIB, Ordering::Release);
    MODAL_PENDING_OPEN.store(true, Ordering::Release);
    crate::undress::request_open_modal(
        TXT_KITCHEN_TITLE,
        TXT_CRIB_BODY,
        TXT_CHOICE_BIKINI,
        TXT_CHOICE_NUDE,
        TXT_CHOICE_DECLINE,
    );
    tracing::info!("intimacy: queued native GTA 6 crib hangout modal choice dialog");
}

/// Called by `undress.rs` on the script thread right after `post_modal_dialog_locked` returns.
pub(crate) fn on_modal_posted(handle: u32) {
    MODAL_PENDING_OPEN.store(false, Ordering::Release);
    if handle != 0 {
        MODAL_HANDLE.store(handle, Ordering::Release);
        tracing::info!("intimacy: native GTA 6 modal choice dialog opened (handle={handle})");
        if MODAL_FROM_MISSION.load(Ordering::Acquire) {
            crate::mandy_sink::acquire_modal_pause_token();
        }
    } else {
        tracing::warn!("intimacy: post_modal_dialog_locked returned 0 (feed manager not ready)");
    }
}

/// Queues dismissing our native modal dialog cleanly if it is open and releases any Phase A pause token.
pub fn dismiss_kitchen_choice_modal() {
    MODAL_PENDING_OPEN.store(false, Ordering::Release);
    crate::mandy_sink::release_modal_pause_token();
    let handle = MODAL_HANDLE.swap(0, Ordering::AcqRel);
    if handle != 0 {
        crate::undress::request_dismiss_modal(handle);
        tracing::info!("intimacy: queued dismiss for native modal (handle={handle})");
    }
}

/// Takes any completed player choice from the native modal dialog: `(choice, from_mission)`.
/// Only consumes Mission/Crib choices (leaves StreetEscort choices for `take_street_escort_choice`).
pub fn take_choice() -> Option<(KitchenChoice, bool)> {
    if MODAL_KIND.load(Ordering::Acquire) == MODAL_KIND_STREET {
        return None;
    }
    let raw = PENDING_CHOICE.swap(CHOICE_NONE, Ordering::AcqRel);
    let choice = match raw {
        CHOICE_BIKINI => KitchenChoice::Bikini,
        CHOICE_NUDE => KitchenChoice::Nude,
        CHOICE_DECLINE => KitchenChoice::Decline,
        _ => return None,
    };
    Some((choice, MODAL_FROM_MISSION.load(Ordering::Acquire)))
}

/// Takes any completed player choice from the native Street Escort negotiation modal.
pub fn take_street_escort_choice() -> Option<KitchenChoice> {
    if MODAL_KIND.load(Ordering::Acquire) != MODAL_KIND_STREET {
        return None;
    }
    let raw = PENDING_CHOICE.swap(CHOICE_NONE, Ordering::AcqRel);
    match raw {
        CHOICE_BIKINI => Some(KitchenChoice::Bikini),
        CHOICE_NUDE => Some(KitchenChoice::Nude),
        CHOICE_DECLINE => Some(KitchenChoice::Decline),
        _ => None,
    }
}

/// Detour of `UIEventBus::Dispatch(bus, uiEvent*)` (`0x14224CD60`).
/// Intercepts `UI_EVENT_CHANNEL_FEED` (`channel == 0`) button events ONLY while our native kitchen
/// choice modal is open, records the chosen option, dismisses the modal cleanly, and swallows the
/// event so no vanilla feed handler reacts to our custom modal.
pub extern "system" fn hook_ui_event_dispatch(bus: usize, event: usize) {
    if is_modal_open() && is_valid_ptr(event) {
        let channel = unsafe { rd::<u32>(event + 0x08) }.unwrap_or(u32::MAX);
        if channel == UI_CHANNEL_FEED {
            let data = unsafe { rd::<usize>(event + 0x18) }.unwrap_or(0);
            if is_valid_ptr(data) {
                let hash = unsafe { rd::<u32>(data + 0x08) }.unwrap_or(0);
                if let Some(choice) = map_feed_event_hash(hash) {
                    let code = match choice {
                        KitchenChoice::Bikini => CHOICE_BIKINI,
                        KitchenChoice::Nude => CHOICE_NUDE,
                        KitchenChoice::Decline => CHOICE_DECLINE,
                    };
                    PENDING_CHOICE.store(code, Ordering::Release);
                    dismiss_kitchen_choice_modal();
                    tracing::info!("intimacy: native modal choice received -> {choice:?} (hash={hash:#010x})");
                    return;
                }
            }
        }
    }

    let orig_addr = ORIG_UI_EVENT_DISPATCH.load(Ordering::Acquire);
    if orig_addr != 0 {
        let orig: extern "system" fn(usize, usize) = unsafe { std::mem::transmute(orig_addr) };
        orig(bus, event);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_native_feed_event_hashes() {
        assert_eq!(map_feed_event_hash(HASH_FEED_ACCEPT), Some(KitchenChoice::Bikini));
        assert_eq!(map_feed_event_hash(HASH_FEED_OPTION), Some(KitchenChoice::Nude));
        assert_eq!(map_feed_event_hash(HASH_FEED_BACK), Some(KitchenChoice::Decline));
        assert_eq!(map_feed_event_hash(0xDEAD_BEEF), None);
    }
}
