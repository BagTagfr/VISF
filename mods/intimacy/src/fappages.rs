//! **Fappages** — 100% Native GTA 6 Backpages Parody Smartphone App for VISF.
//!
//! Zero savegame mutation, zero external textures, zero fake UI overlays:
//! - Injects a native `"Fappages"` app tile onto Jason's smartphone home screen
//!   (`UiHomeScreenApp._homeScreenDynamicAppList` -> `app_tile`, `_cellphoneAppId = 0x4641_5050`,
//!   custom `"FP"` icon `0x13F9_A5AA_F101_67D0` packed into unused `APP_ICON_GROUP_MESSENGER`
//!   slot in `ttdb_ui.ttpf`) via the proven
//!   `fwuiUIItemCreatorConversion::OnFullRefresh` (`0x14100C570`) + `CreateAndInsertUIItem` (`0x141998390`) hook.
//! - Uses GTA 6's native `app_news` (`to_app_news = 0xC2B1_577A`) — zero splash screen and zero hardcoded
//!   news logos — as an authentic classic mobile Backpage (`m.backpage.com`) classifieds feed:
//!   - Row 0 (`BreakingNews` -> `hero_article_card_list_item`): `"SPONSORED • TOP AD • FAPPAGES VICE CITY"`
//!     hero listing with full portrait, headline, club/rate subtitle.
//!   - Rows 1..9 (`Standard` -> `article_card_list_item`): compact mobile Backpage classifieds rows
//!     with bold headline, neighborhood/rate/availability, and native `200×200` stripper portrait thumbnail.
//!   - Ad Detail (`app_news_article`, `to_news_article_screen = 0xA7AF_70D9`): clean breadcrumb bar
//!     (`"Fappages > Vice City > Escorts"`), large `768×768` native portrait (`GRID_SML_P_CARD_DANCE_*`
//!     already shipping in `ttdb_ui.ttpf`), and full multi-paragraph rich-text Backpage ad copy.
//! - Native `"Text <Name> to Book ($...)"` `CUiPrompt` on the ad detail page hands straight into VISF's
//!   live-verified native **WhatUp!** chatroom (`phone.rs`) for authentic Backpage `"TEXT ONLY"` booking,
//!   dispatching the real in-game `fr1` stripper ped via `bootycall::request_start_companion` with her
//!   exact skin-tone-matched nipples, areolas, and whitelisted `FEM_GENITALS`!

use std::cell::UnsafeCell;
use std::ffi::CStr;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU8, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use crate::bootycall::CompanionSpec;
use crate::math::Vec3;
use crate::rva::{
    ActiveProtagonist, RVA_CPAR_DATAMODEL_PROP_VTABLE, RVA_CREATE_PAR_DATAMODEL_NODE, RVA_DYNAMIC_LIST_CTOR,
    RVA_DYNAMIC_LIST_GET_PAR_STRUCT, RVA_DYNAMIC_LIST_GET_SLOT, RVA_DYNAMIC_LIST_RESIZE,
    RVA_DYNAMIC_LIST_SET_ELEMENT, RVA_DYNAMIC_LIST_VTABLE, RVA_PAR_ATTR_BINDING_RW,
    RVA_PAR_ATTR_BINDING_RW_VTABLE, RVA_PAR_DATAMODEL_BIND, RVA_PAR_MANAGER_PTR, RVA_PAR_REGISTER_STATIC,
    RVA_PURECALL_STUB, RVA_UI_DATAMODEL_BUILD_PATH, RVA_UI_DATAMODEL_MGR_PTR, RVA_UI_DATAMODEL_NOTIFY_PROP,
    RVA_UI_DATAMODEL_REGISTER_ROOT, RVA_UI_ITEM_CREATOR_CREATE_ITEM, RVA_UI_PATH_DATA_CONTEXT_VTABLE,
    active_protagonist, base, is_cellphone_active, is_on_mission, is_ped_live, is_valid_ptr, local_player_ped, rd,
    request_cellphone_transition,
};
use crate::undress::{
    FemaleNudeProfile, ITEM_GENITALS_DEEP_BROWN, ITEM_GENITALS_FAIR_ASIAN, ITEM_GENITALS_LIGHT_CAU,
    ITEM_GENITALS_OLIVE_LATINA, ITEM_GENITALS_VICKI_TAN, MaleNudeProfile,
};

// =================================================================================================
// Verified GTA 6 Club Exterior Pickup Coordinates (`common.rpf/7a4b597030b89851`)
// =================================================================================================

/// The Jack of Hearts (Crosstown, Vice City) — `LOCATION_JACKOFHEARTS_NAME`.
pub const CLUB_JACK_OF_HEARTS_POS: Vec3 = Vec3::new(-676.60, 1231.90, 2.80);
/// Delights Cabaret (Port Gellhorn) — `LOCATION_DELIGHTSCLUB_NAME`.
pub const CLUB_DELIGHTS_POS: Vec3 = Vec3::new(-6361.24, 3588.36, 7.80);
/// NINE1NINE (Downtown North, Vice City) — `LOCATION_NINE1NINE_NAME`.
pub const CLUB_NINE1NINE_POS: Vec3 = Vec3::new(-669.54, 472.70, 4.91);
/// Shore Club (Vice City) — `LOCATION_SHORE_CLUB_NAME` (`common.rpf@132000`).
pub const CLUB_SHORE_CLUB_POS: Vec3 = Vec3::new(-386.07, 1044.62, 3.30);

// =================================================================================================
// Verified Native TiledTextureId Hashes (`GTA 6\data\ttdb\ui\ttdb_ui.ttpf`, MurmurHash3_x64 ns=2)
// =================================================================================================

const TEX_APP_ICON_FAPPAGES: u64 = 0x13F9_A5AA_F101_67D0; // 128x128 custom Vice City "FP" + heart icon (unused `APP_ICON_GROUP_MESSENGER` slot)
const TEX_APP_ICON_DATING_SMALL: u64 = TEX_APP_ICON_FAPPAGES; // use custom "FP" badge inside Fappages listings/articles too
const TEX_CONTACT_VICKI: u64 = 0x9FA9_6A34_6534_3C0D; // 128x128 `CONTACT_VICKI`
const TEX_CONTACT_NICOLE: u64 = 0xB6F5_7F01_60FD_16FC; // 128x128 `CONTACT_NICOLE`

// Native 512x1024 collectible dancer portrait cards in `ttdb_ui.ttpf`:
const PORTRAIT_PRICILLA: u64 = 0xB709_8AE7_3F56_FB6C; // GRID_SML_P_CARD_DANCE_J_C11_V01
const PORTRAIT_MONALISA: u64 = 0x9CFF_D019_BA19_BEF0; // GRID_SML_P_CARD_DANCE_J_C08_V01
const PORTRAIT_VICKI: u64 = 0x4A07_524D_4663_AD30; // GRID_SML_P_CARD_DANCE_D_C01_V01
const PORTRAIT_LEXI: u64 = 0xC071_7576_C9A7_6A75; // GRID_SML_P_CARD_DANCE_J_C09_V01
const PORTRAIT_ZARIA: u64 = 0xE697_5375_22C8_CF9C; // GRID_SML_P_CARD_DANCE_J_C07_V01
const PORTRAIT_VANESSA: u64 = 0xF25D_F05B_BA81_00D7; // GRID_SML_P_CARD_DANCE_J_C10_V01
const PORTRAIT_JADA: u64 = 0x03C6_6C11_6EC7_8520; // GRID_SML_P_CARD_DANCE_J_C12_V01
const PORTRAIT_MALENA: u64 = 0x33D7_0497_4970_EB74; // GRID_SML_P_CARD_DANCE_J_C05_V01
const PORTRAIT_NICOLE: u64 = 0x4463_C1C0_394E_F267; // GRID_SML_P_CARD_DANCE_D_C02_V01
const PORTRAIT_SERENA: u64 = 0xFA7F_8EFC_38EA_66C0; // GRID_SML_P_CARD_DANCE_N_C10_V01

// Verified `BODYNIPPLES` / `AREOLAS` / `STAGE_SKIN` item hashes from `packs.rpf`:
const NIP_LIGHT_CAU: u32 = 0x768F_20FB;
const NIP_VICKI: u32 = 0xC4F3_ABEA;
const NIP_DEEP_BROWN: u32 = 0x42D6_759A;
const NIP_OLIVE_LATINA: u32 = 0xC132_81A0;
const NIP_FAIR_ASIAN: u32 = 0x1E03_60B1;

const AREO_PRICILLA: u32 = 0x5B0D_65BE;
const AREO_VICKI: u32 = 0xB6EB_5CA8;
const AREO_DEEP_A: u32 = 0xB3AC_D627;
const AREO_DEEP_B: u32 = 0xB333_9615;
const AREO_WARM: u32 = 0x7998_A2D4;
const STAGE_SKIN_VICKI: u32 = 0xCE4D_EE0E;

// =================================================================================================
// Featured 10-Dancer Verified Fappages Roster (All 3 Clubs & All 5 Skin Tones)
// =================================================================================================

pub const AD_COUNT: usize = 10;

/// One verified Fappages Backpage classified ad backed by a real GTA 6 `fr1` stripper ped.
#[derive(Clone, Copy)]
pub struct FappagesAd {
    pub display_name: &'static str,
    pub display_name_cstr: &'static CStr,
    pub club_name: &'static str,
    pub rate_usd: u32,
    pub model_key: u64,
    pub outfit_id: Option<u32>,
    pub portrait_tex_id: u64,
    pub badge_tex_id: u64,
    pub pickup_pos: Vec3,
    pub pickup_area_name: &'static str,
    pub nude_profile: FemaleNudeProfile,
    pub headline_cstr: &'static CStr,
    pub subtitle_cstr: &'static CStr,
    pub body_cstr: &'static CStr,
    pub chat_opening_cstr: &'static CStr,
    pub chat_resp_cstr: &'static CStr,
    pub chat_reply_crib_cstr: &'static CStr,
    pub chat_reply_club_cstr: &'static CStr,
}

impl FappagesAd {
    pub const fn name_label_hash(&self, idx: usize) -> u32 {
        TXT_AD_NAME_BASE + idx as u32
    }

    pub const fn to_companion_spec(&self, idx: usize) -> CompanionSpec {
        CompanionSpec {
            display_name: self.display_name,
            model_key: self.model_key,
            outfit_id: self.outfit_id,
            prompt_name_hash: self.name_label_hash(idx),
            pickup_pos: self.pickup_pos,
            pickup_area_name: self.pickup_area_name,
            requires_pipework: false,
            is_mandy_bootycall: false,
            rate_usd: self.rate_usd,
            nude_profile: self.nude_profile,
            male_nude_profile: None,
        }
    }
}

pub const FAPPAGES_ADS: [FappagesAd; AD_COUNT] = [
    // [0] SPONSORED TOP AD — Pricilla Pace (Jack of Hearts, Light Caucasian, cs_pricilla_pace)
    FappagesAd {
        display_name: "Pricilla Pace",
        display_name_cstr: c"Pricilla Pace",
        club_name: "Jack of Hearts",
        rate_usd: 300,
        model_key: 0x60C2_ED33_168C_A0AB, // cs_pricilla_pace
        outfit_id: Some(0x8E5C_B42E),      // bikini bra + g-string + thigh-high boots + fishnet
        portrait_tex_id: PORTRAIT_PRICILLA,
        badge_tex_id: TEX_APP_ICON_DATING_SMALL,
        pickup_pos: CLUB_JACK_OF_HEARTS_POS,
        pickup_area_name: "The Jack of Hearts in Crosstown",
        nude_profile: FemaleNudeProfile::stripper(NIP_LIGHT_CAU, AREO_PRICILLA, 0, ITEM_GENITALS_LIGHT_CAU),
        headline_cstr: c"TOP EARNER!! PRICILLA PACE - 25 (Crosstown) 100% REAL PICS",
        subtitle_cstr: c"Jack of Hearts  |  $300/hr  |  Incall & Outcall  |  Verified",
        body_cstr: c"~g~[BOOK NOW - $300] Press ~INPUT_CELLPHONE_SELECT~ (A / Enter) to Text & Book!~s~~n~~n~~b~FAPPAGES VICE CITY >> ESCORTS >> CROSSTOWN~s~~n~~n~Hey handsome ;) It's Pricilla — #1 Top Earner at Jack of Hearts (@PriscillaKilla637). Tired of fakes & catfish? 100% REAL PICS, fishnets, thigh-highs, and zero rush.~n~~n~~y~RATES:~s~ $300 Full Hour | Outcall to your crib OR scoop me outside Jack of Hearts.~n~~n~~r~RULES:~s~ TEXT ONLY — NO BLOCKED NUMBERS, NO COPS, SERIOUS GENTLEMEN ONLY.",
        chat_opening_cstr: c"Hey handsome ;) Saw you looking at my Fappages Top Ad. Want me to pull up to your place or scoop me at Jack of Hearts?",
        chat_resp_cstr: c"Book Pricilla Pace ($300) — let's meet up!",
        chat_reply_crib_cstr: c"Mmm say less babe. Heading right over to your crib now ;)",
        chat_reply_club_cstr: c"Bet ;) Meet me outside Jack of Hearts in Crosstown — I'm ready.",
    },
    // [1] MonaLi$a (Jack of Hearts, Deep Brown/Black, cs_monalisa)
    FappagesAd {
        display_name: "MonaLi$a",
        display_name_cstr: c"MonaLi$a",
        club_name: "Jack of Hearts",
        rate_usd: 250,
        model_key: 0x79E5_A547_7516_F1E9, // cs_monalisa
        outfit_id: Some(0xCEF1_74EC),      // pasties + bustier + g-string + stockings + heels
        portrait_tex_id: PORTRAIT_MONALISA,
        badge_tex_id: TEX_APP_ICON_DATING_SMALL,
        pickup_pos: CLUB_JACK_OF_HEARTS_POS,
        pickup_area_name: "The Jack of Hearts in Crosstown",
        nude_profile: FemaleNudeProfile::stripper(NIP_DEEP_BROWN, AREO_DEEP_A, 0, ITEM_GENITALS_DEEP_BROWN),
        headline_cstr: c"MONALI$A - 26 (Crosstown) MONEY MAKER * LATE NIGHT SPECIAL",
        subtitle_cstr: c"Jack of Hearts  |  $250/hr  |  Outcall / Pickup  |  Text Only",
        body_cstr: c"~g~[BOOK NOW - $250] Press ~INPUT_CELLPHONE_SELECT~ (A / Enter) to Text & Book!~s~~n~~n~~b~FAPPAGES VICE CITY >> ESCORTS >> CROSSTOWN~s~~n~~n~Seduction Saturdays headliner at Jack of Hearts, now taking private after-hours bookings. Thick curves, silk bustier, and VIP energy from the second I walk through your door.~n~~n~~y~DONATION:~s~ $250/hr — Cash app or bills on the nightstand.~n~~n~~r~TEXT ONLY:~s~ Don't waste my time, I don't play games.",
        chat_opening_cstr: c"Hey baby, MonaLi$a from Fappages ;) You trying to book a private session tonight?",
        chat_resp_cstr: c"Book MonaLi$a ($250) — let's meet up!",
        chat_reply_crib_cstr: c"On my way to your place right now baby. Leave the door unlocked ;)",
        chat_reply_club_cstr: c"Pull up outside Jack of Hearts and I'll hop right in ;)",
    },
    // [2] Vicki (Delights Cabaret, Tanned Caucasian, cs_vicki — live-verified genitals!)
    FappagesAd {
        display_name: "Vicki",
        display_name_cstr: c"Vicki",
        club_name: "Delights Cabaret",
        rate_usd: 200,
        model_key: 0x6307_3D1E_E4A0_783A, // cs_vicki
        outfit_id: Some(0x369F_D089),      // bikini + g-string + combat boots
        portrait_tex_id: PORTRAIT_VICKI,
        badge_tex_id: TEX_CONTACT_VICKI,
        pickup_pos: CLUB_DELIGHTS_POS,
        pickup_area_name: "Delights Cabaret in Port Gellhorn",
        nude_profile: FemaleNudeProfile::stripper(NIP_VICKI, AREO_VICKI, STAGE_SKIN_VICKI, ITEM_GENITALS_VICKI_TAN),
        headline_cstr: c"VICKI - 24 (Port Gellhorn) ULTIMATE EXPERIENCE!! TONIGHT ONLY",
        subtitle_cstr: c"Delights Cabaret  |  $200/hr  |  Incall & Outcall  |  Verified",
        body_cstr: c"~g~[BOOK NOW - $200] Press ~INPUT_CELLPHONE_SELECT~ (A / Enter) to Text & Book!~s~~n~~n~~b~FAPPAGES LEONIDA >> ESCORTS >> PORT GELLHORN~s~~n~~n~Hey y'all, it's Vicki from Delights Cabaret (@VickiSings)! Off stage early tonight and looking for some fun. Sun-kissed tan, wild attitude, and I promise I'm way more fun off the pole than on it.~n~~n~~y~RATES:~s~ $200/hr | Happy to drive over to your place or meet outside Delights.~n~~n~~r~NO DRAMA — TEXT TO BOOK!~s~",
        chat_opening_cstr: c"Hey cutie! Vicki from Fappages / Delights Cabaret ;) Ready for the ultimate experience?",
        chat_resp_cstr: c"Book Vicki ($200) — let's meet up!",
        chat_reply_crib_cstr: c"Hell yeah! Pulling up to your crib in a minute ;)",
        chat_reply_club_cstr: c"Awesome! Come grab me right outside Delights Cabaret in Port Gellhorn.",
    },
    // [3] Lexi Campbell (Jack of Hearts, Deep Brown/Black, cs_lexy_campbell)
    FappagesAd {
        display_name: "Lexi Campbell",
        display_name_cstr: c"Lexi Campbell",
        club_name: "Jack of Hearts",
        rate_usd: 250,
        model_key: 0xEF81_C48F_4BD4_0ADD, // cs_lexy_campbell
        outfit_id: Some(0x7D45_8995),      // bikini + g-string + thigh-high boots
        portrait_tex_id: PORTRAIT_LEXI,
        badge_tex_id: TEX_APP_ICON_DATING_SMALL,
        pickup_pos: CLUB_JACK_OF_HEARTS_POS,
        pickup_area_name: "The Jack of Hearts in Crosstown",
        nude_profile: FemaleNudeProfile::stripper(NIP_DEEP_BROWN, AREO_DEEP_A, 0, ITEM_GENITALS_DEEP_BROWN),
        headline_cstr: c"FLEXY LEXY - 23 (Crosstown) SUPER FLEXIBLE * PRIVATE SHOW",
        subtitle_cstr: c"Jack of Hearts  |  $250/hr  |  Verified Pics  |  Available Now",
        body_cstr: c"~g~[BOOK NOW - $250] Press ~INPUT_CELLPHONE_SELECT~ (A / Enter) to Text & Book!~s~~n~~n~~b~FAPPAGES VICE CITY >> ESCORTS >> CROSSTOWN~s~~n~~n~They call me @FlexyLexy_80085 for a reason ;) Gymnastics background, thigh-high boots, and I love trying every position in the book.~n~~n~~y~RATES:~s~ $250/hr | Available NOW for outcall or Crosstown pickup.~n~~n~~r~TEXT ONLY — SERIOUS INQUIRIES ONLY!~s~",
        chat_opening_cstr: c"Heyyy ;) Lexi from Fappages! Looking for a little flexibility tonight?",
        chat_resp_cstr: c"Book Lexi Campbell ($250) — let's meet up!",
        chat_reply_crib_cstr: c"Yay! Heading straight over to your crib now babe ;)",
        chat_reply_club_cstr: c"Come scoop me outside Jack of Hearts — I'm already out front!",
    },
    // [4] Zaria "RI RI" Luckett (Jack of Hearts, Deep Brown/Black, cs_zaria_luckett)
    FappagesAd {
        display_name: "Zaria",
        display_name_cstr: c"Zaria",
        club_name: "Jack of Hearts",
        rate_usd: 225,
        model_key: 0x8382_622E_1338_4057, // cs_zaria_luckett
        outfit_id: Some(0xE3E9_9158),      // bikini + g-string + heels
        portrait_tex_id: PORTRAIT_ZARIA,
        badge_tex_id: TEX_APP_ICON_DATING_SMALL,
        pickup_pos: CLUB_JACK_OF_HEARTS_POS,
        pickup_area_name: "The Jack of Hearts in Crosstown",
        nude_profile: FemaleNudeProfile::stripper(NIP_DEEP_BROWN, AREO_DEEP_B, 0, ITEM_GENITALS_DEEP_BROWN),
        headline_cstr: c"ZARIA 'RI RI' - 24 (Crosstown) VIP PRIVATE * NO RUSH",
        subtitle_cstr: c"Jack of Hearts  |  $225/hr  |  Incall & Outcall  |  New Ad",
        body_cstr: c"~g~[BOOK NOW - $225] Press ~INPUT_CELLPHONE_SELECT~ (A / Enter) to Text & Book!~s~~n~~n~~b~FAPPAGES VICE CITY >> ESCORTS >> CROSSTOWN~s~~n~~n~Ri Ri here — fresh off the midnight shift at Jack of Hearts and still hyped up. Clean, discreet, smells like vanilla and bad decisions.~n~~n~~y~RATES:~s~ $225/hr | Outcall to your place or pickup in Crosstown.~n~~n~~r~DISCREET GENTLEMEN ONLY — TEXT TO BOOK.~s~",
        chat_opening_cstr: c"What's up babe, it's Ri Ri from Fappages ;) Still looking for company?",
        chat_resp_cstr: c"Book Zaria ($225) — let's meet up!",
        chat_reply_crib_cstr: c"Say no more, I'm pulling up to your crib right now ;)",
        chat_reply_club_cstr: c"Meet me right outside Jack of Hearts and let's ride.",
    },
    // [5] Vanessa (Jack of Hearts, Olive/Latina, cs_vanessa)
    FappagesAd {
        display_name: "Vanessa",
        display_name_cstr: c"Vanessa",
        club_name: "Jack of Hearts",
        rate_usd: 225,
        model_key: 0xA1CB_1F3B_6345_36DA, // cs_vanessa
        outfit_id: Some(0x1042_9C6D),      // minidress + g-string + heels
        portrait_tex_id: PORTRAIT_VANESSA,
        badge_tex_id: TEX_APP_ICON_DATING_SMALL,
        pickup_pos: CLUB_JACK_OF_HEARTS_POS,
        pickup_area_name: "The Jack of Hearts in Crosstown",
        nude_profile: FemaleNudeProfile::stripper(NIP_OLIVE_LATINA, AREO_WARM, 0, ITEM_GENITALS_OLIVE_LATINA),
        headline_cstr: c"SPICY LATINA VANESSA - 23 (Crosstown) 100% REAL * HOT",
        subtitle_cstr: c"Jack of Hearts  |  $225/hr  |  Latina  |  Available Now",
        body_cstr: c"~g~[BOOK NOW - $225] Press ~INPUT_CELLPHONE_SELECT~ (A / Enter) to Text & Book!~s~~n~~n~~b~FAPPAGES VICE CITY >> ESCORTS >> CROSSTOWN~s~~n~~n~Hola papi ;) Vanessa here — Vice City born and raised, tight minidress, high heels, and all natural curves. Zero attitude, 100% girlfriend vibe.~n~~n~~y~RATES:~s~ $225/hr | Text me your spot or scoop me by Jack of Hearts.~n~~n~~r~NO BLOCKED CALLS — TEXT ONLY!~s~",
        chat_opening_cstr: c"Hola papi ;) Vanessa from Fappages! Want me to come keep you warm?",
        chat_resp_cstr: c"Book Vanessa ($225) — let's meet up!",
        chat_reply_crib_cstr: c"Si papi ;) Heading straight to your place right now!",
        chat_reply_club_cstr: c"Come pick me up outside Jack of Hearts papi ;)",
    },
    // [6] Jada Watts (Jack of Hearts, Deep Brown/Black, cs_jada_watts)
    FappagesAd {
        display_name: "Jada Watts",
        display_name_cstr: c"Jada Watts",
        club_name: "Jack of Hearts",
        rate_usd: 200,
        model_key: 0xFFC7_A298_FA5E_0088, // cs_jada_watts
        outfit_id: Some(0x1E93_D4A4),      // triangle bra + swim bottom + heels
        portrait_tex_id: PORTRAIT_JADA,
        badge_tex_id: TEX_APP_ICON_DATING_SMALL,
        pickup_pos: CLUB_JACK_OF_HEARTS_POS,
        pickup_area_name: "The Jack of Hearts in Crosstown",
        nude_profile: FemaleNudeProfile::stripper(NIP_DEEP_BROWN, AREO_DEEP_A, 0, ITEM_GENITALS_DEEP_BROWN),
        headline_cstr: c"JADA WATTS - 22 (Crosstown) YOUNG & WILD * LATE NIGHT",
        subtitle_cstr: c"Jack of Hearts  |  $200/hr  |  Outcall / Pickup  |  Verified",
        body_cstr: c"~g~[BOOK NOW - $200] Press ~INPUT_CELLPHONE_SELECT~ (A / Enter) to Text & Book!~s~~n~~n~~b~FAPPAGES VICE CITY >> ESCORTS >> CROSSTOWN~s~~n~~n~New to Fappages! Jada from Jack of Hearts — energetic, playful, and always down for a good time after my shift.~n~~n~~y~RATES:~s~ $200/hr | Outcall right to your house or Crosstown pickup.~n~~n~~r~BE RESPECTFUL — TEXT TO BOOK.~s~",
        chat_opening_cstr: c"Hey! Jada from Fappages ;) You up for some late night fun?",
        chat_resp_cstr: c"Book Jada Watts ($200) — let's meet up!",
        chat_reply_crib_cstr: c"On my way over to your crib now! See you in a sec ;)",
        chat_reply_club_cstr: c"I'm right outside Jack of Hearts — come scoop me!",
    },
    // [7] Malena (Jack of Hearts — Fair/Asian stage dancer, hc_stripper_joh_head_fr1_asi_005_m)
    FappagesAd {
        display_name: "Malena",
        display_name_cstr: c"Malena",
        club_name: "Jack of Hearts",
        rate_usd: 275,
        model_key: 0x4280_DAAF_AEE2_7BD2, // JOH main stage pool (@6f87010)
        outfit_id: Some(0xF1A6_EE80),      // look#83 hc_stripper_joh_head_fr1_asi_005_m
        portrait_tex_id: PORTRAIT_MALENA,
        badge_tex_id: TEX_APP_ICON_DATING_SMALL,
        pickup_pos: CLUB_JACK_OF_HEARTS_POS,
        pickup_area_name: "The Jack of Hearts in Crosstown",
        nude_profile: FemaleNudeProfile::stripper(NIP_FAIR_ASIAN, AREO_WARM, 0, ITEM_GENITALS_FAIR_ASIAN),
        headline_cstr: c"EXOTIC ASIAN BEAUTY MALENA - 23 (Crosstown) VIP DOLL",
        subtitle_cstr: c"Jack of Hearts  |  $275/hr  |  Petite & Sweet  |  Text Only",
        body_cstr: c"~g~[BOOK NOW - $275] Press ~INPUT_CELLPHONE_SELECT~ (A / Enter) to Text & Book!~s~~n~~n~~b~FAPPAGES VICE CITY >> ESCORTS >> CROSSTOWN~s~~n~~n~Silky skin, petite body, and unforgettable private dances. Off the Jack of Hearts main stage tonight for select VIP guests only.~n~~n~~y~RATES:~s~ $275/hr | Outcall or Crosstown pickup.~n~~n~~r~100% REAL — TEXT ONLY, NO GAMES.~s~",
        chat_opening_cstr: c"Hi sweetie ;) Malena from Fappages! Ready for a VIP private session?",
        chat_resp_cstr: c"Book Malena ($275) — let's meet up!",
        chat_reply_crib_cstr: c"Heading over to your place now sweetie ;)",
        chat_reply_club_cstr: c"Come pick me up outside Jack of Hearts — waiting for you!",
    },
    // [8] Nicole (Delights Cabaret — Light Caucasian stage dancer, hc_stripper_delights_head_fr1_cau_000)
    FappagesAd {
        display_name: "Nicole",
        display_name_cstr: c"Nicole",
        club_name: "Delights Cabaret",
        rate_usd: 180,
        model_key: 0x56B0_67BC_55B5_3E42, // Delights main stage pool (@70ec010)
        outfit_id: Some(0x893F_BE0E),      // look#20 hc_stripper_delights_head_fr1_cau_000
        portrait_tex_id: PORTRAIT_NICOLE,
        badge_tex_id: TEX_CONTACT_NICOLE,
        pickup_pos: CLUB_DELIGHTS_POS,
        pickup_area_name: "Delights Cabaret in Port Gellhorn",
        nude_profile: FemaleNudeProfile::stripper(NIP_LIGHT_CAU, AREO_VICKI, 0, ITEM_GENITALS_LIGHT_CAU),
        headline_cstr: c"NICOLE - 25 (Port Gellhorn) GIRL NEXT DOOR * AFTER HOURS",
        subtitle_cstr: c"Delights Cabaret  |  $180/hr  |  Best Deal  |  Available Now",
        body_cstr: c"~g~[BOOK NOW - $180] Press ~INPUT_CELLPHONE_SELECT~ (A / Enter) to Text & Book!~s~~n~~n~~b~FAPPAGES LEONIDA >> ESCORTS >> PORT GELLHORN~s~~n~~n~Sweet face, naughty mind ;) Dancer at Delights Cabaret looking to unwind with a cool guy tonight. Best rates in Leonida and zero clock-watching.~n~~n~~y~RATES:~s~ $180/hr | Outcall to your crib or meet me at Delights.~n~~n~~r~TEXT ONLY — SERIOUS GUYS ONLY!~s~",
        chat_opening_cstr: c"Hey! Nicole from Fappages ;) Saw you clicked my ad — wanna hang out?",
        chat_resp_cstr: c"Book Nicole ($180) — let's meet up!",
        chat_reply_crib_cstr: c"On my way to your place now! See you in a few ;)",
        chat_reply_club_cstr: c"Come grab me outside Delights Cabaret in Port Gellhorn!",
    },
    // [9] Serena (NINE1NINE — Olive/Latina stage dancer, hc_stripper_nine1nine_head_fr1_lat_007)
    FappagesAd {
        display_name: "Serena",
        display_name_cstr: c"Serena",
        club_name: "NINE1NINE",
        rate_usd: 350,
        model_key: 0xE40E_6405_A4E8_DE3C, // NINE1NINE Latina stage pool (@731e010)
        outfit_id: Some(0x9F7C_D4AD),      // hc_stripper_nine1nine_head_fr1_lat_007
        portrait_tex_id: PORTRAIT_SERENA,
        badge_tex_id: TEX_APP_ICON_DATING_SMALL,
        pickup_pos: CLUB_NINE1NINE_POS,
        pickup_area_name: "NINE1NINE in Downtown Vice City",
        nude_profile: FemaleNudeProfile::stripper(NIP_OLIVE_LATINA, AREO_WARM, 0, ITEM_GENITALS_OLIVE_LATINA),
        headline_cstr: c"NINE1NINE VIP MODEL SERENA - 24 (Downtown) LUXURY ESCORT",
        subtitle_cstr: c"NINE1NINE  |  $350/hr  |  Downtown VIP  |  Verified",
        body_cstr: c"~g~[BOOK NOW - $350] Press ~INPUT_CELLPHONE_SELECT~ (A / Enter) to Text & Book!~s~~n~~n~~b~FAPPAGES VICE CITY >> ESCORTS >> DOWNTOWN~s~~n~~n~Downtown's finest from NINE1NINE. High-end Latina stunner for gentlemen who appreciate class in public and absolute filth behind closed doors.~n~~n~~y~DONATION:~s~ $350/hr | Private outcall OR Downtown pickup at NINE1NINE.~n~~n~~r~HIGH ROLLERS ONLY — TEXT TO BOOK.~s~",
        chat_opening_cstr: c"Hey babe ;) Serena from NINE1NINE / Fappages. Ready for a luxury night?",
        chat_resp_cstr: c"Book Serena ($350) — let's meet up!",
        chat_reply_crib_cstr: c"My driver is dropping me at your place now babe ;)",
        chat_reply_club_cstr: c"Pull up outside NINE1NINE Downtown — I'll step right out.",
    },
];

// =================================================================================================
// Lucia's 10-Man Fappages Men's Edition Roster (Real GTA 6 `mr1` Male Strippers & Club VIPs)
// =================================================================================================

// Verified stock 128×128 male `CONTACT_*` portraits in `ttdb_ui.ttpf` (`mm3_64` seed=0):
const TEX_MALE_MARIO: u64 = 0x8718_D2E7_FC0D_5072; // contact_andres
const TEX_MALE_LANCE: u64 = 0x14CE_C0E2_43D2_E6FF; // contact_kevin
const TEX_MALE_LUCKY: u64 = 0xD3E4_1DD5_51E7_BFAD; // contact_diego
const TEX_MALE_ANDRE: u64 = 0x7E42_37A6_EA01_B407; // contact_kai
const TEX_MALE_JOHN: u64 = 0xDF3C_A0BC_2BB4_7F9F; // contact_kyle
const TEX_MALE_GIORGIO: u64 = 0x5C26_749D_6E6E_4E7F; // contact_giorgio
const TEX_MALE_OMAR: u64 = 0x23B6_670B_CC44_84D0; // contact_karim
const TEX_MALE_JUICY: u64 = 0x8354_75D2_46C0_D639; // contact_jalen
const TEX_MALE_TIPDOLLAZ: u64 = 0x9C05_25B9_1669_3BEA; // contact_tyrone
const TEX_MALE_ROCCO: u64 = 0xAAE0_F496_7225_2FDD; // contact_vinny

pub const FAPPAGES_MALE_ADS: [FappagesAd; AD_COUNT] = [
    // [0] Mario — `cs_mario_the_dancer` (`mr1_lat`, 11 outfits, canonical male stripper)
    FappagesAd {
        display_name: "Mario",
        display_name_cstr: c"Mario",
        club_name: "NINE1NINE",
        rate_usd: 250,
        model_key: 0x3197_48DE_90CE_237C, // cs_mario_the_dancer (@38af010)
        outfit_id: None,
        portrait_tex_id: TEX_MALE_MARIO,
        badge_tex_id: TEX_APP_ICON_DATING_SMALL,
        pickup_pos: CLUB_NINE1NINE_POS,
        pickup_area_name: "NINE1NINE in Downtown Vice City",
        nude_profile: FemaleNudeProfile::lucia_default(),
        headline_cstr: c"*** MARIO THE DANCER *** NINE1NINE HEADLINER - LATINO STUD",
        subtitle_cstr: c"NINE1NINE  |  $250/hr  |  Incall & Outcall  |  Verified",
        body_cstr: c"~g~[BOOK NOW - $250] Press ~INPUT_CELLPHONE_SELECT~ (A / Enter) to Text & Book!~s~~n~~n~~b~FAPPAGES VICE CITY >> MEN >> DOWNTOWN~s~~n~~n~Vice City's #1 Latino stage dancer from NINE1NINE. Private lap dances, strong hands, and all-night stamina for ladies who know what they want.~n~~n~~y~DONATION:~s~ $250/hr | Private outcall to your crib OR Downtown pickup outside NINE1NINE.~n~~n~~r~LADIES ONLY — TEXT TO BOOK.~s~",
        chat_opening_cstr: c"Hola mami ;) Mario from NINE1NINE / Fappages. Want a private show tonight?",
        chat_resp_cstr: c"Book Mario ($250) — come over!",
        chat_reply_crib_cstr: c"Grabbing my jacket now mami — walking right up to your place ;)",
        chat_reply_club_cstr: c"Pull up outside NINE1NINE Downtown — I'll hop right in.",
    },
    // [1] Lance — `cs_lance_the_dancer` (`mr1_cau`, canonical male stripper)
    FappagesAd {
        display_name: "Lance",
        display_name_cstr: c"Lance",
        club_name: "NINE1NINE",
        rate_usd: 225,
        model_key: 0x97EB_860B_08D7_BFB4, // cs_lance_the_dancer (@37b7010)
        outfit_id: None,
        portrait_tex_id: TEX_MALE_LANCE,
        badge_tex_id: TEX_APP_ICON_DATING_SMALL,
        pickup_pos: CLUB_NINE1NINE_POS,
        pickup_area_name: "NINE1NINE in Downtown Vice City",
        nude_profile: FemaleNudeProfile::lucia_default(),
        headline_cstr: c"LANCE - 27 (Downtown) MALE STRIPPER & PRIVATE ENTERTAINER",
        subtitle_cstr: c"NINE1NINE  |  $225/hr  |  Outcall / Pickup  |  Verified",
        body_cstr: c"~g~[BOOK NOW - $225] Press ~INPUT_CELLPHONE_SELECT~ (A / Enter) to Text & Book!~s~~n~~n~~b~FAPPAGES VICE CITY >> MEN >> DOWNTOWN~s~~n~~n~VIP male dancer off shift from NINE1NINE. Built, attentive, and down for private house calls anywhere in Leonida.~n~~n~~y~DONATION:~s~ $225/hr | Straight to your place OR scoop me at NINE1NINE.~n~~n~~r~SERIOUS INQUIRIES — TEXT ONLY.~s~",
        chat_opening_cstr: c"Hey gorgeous ;) Lance from Fappages. Ready to unwind after my set?",
        chat_resp_cstr: c"Book Lance ($225) — let's meet up!",
        chat_reply_crib_cstr: c"On my way to your door right now babe ;)",
        chat_reply_club_cstr: c"I'm out front of NINE1NINE — pull up whenever you're ready.",
    },
    // [2] Lucky — `cs_lucky_the_dancer` (`mr1_lat`, 5 outfits, canonical male stripper)
    FappagesAd {
        display_name: "Lucky",
        display_name_cstr: c"Lucky",
        club_name: "Delights Cabaret",
        rate_usd: 200,
        model_key: 0x67BD_B9CC_6A2F_38BD, // cs_lucky_the_dancer (@3857010)
        outfit_id: None,
        portrait_tex_id: TEX_MALE_LUCKY,
        badge_tex_id: TEX_APP_ICON_DATING_SMALL,
        pickup_pos: CLUB_DELIGHTS_POS,
        pickup_area_name: "Delights Cabaret in Port Gellhorn",
        nude_profile: FemaleNudeProfile::lucia_default(),
        headline_cstr: c"LUCKY - 25 (Port Gellhorn) DELIGHTS MALE DANCER - NO RUSH",
        subtitle_cstr: c"Delights Cabaret  |  $200/hr  |  Incall & Outcall  |  Verified",
        body_cstr: c"~g~[BOOK NOW - $200] Press ~INPUT_CELLPHONE_SELECT~ (A / Enter) to Text & Book!~s~~n~~n~~b~FAPPAGES VICE CITY >> MEN >> PORT GELLHORN~s~~n~~n~They call me Lucky for a reason ;) Main-stage dancer from Delights Cabaret. Slow hands, zero rush, and guaranteed to leave you breathless.~n~~n~~y~DONATION:~s~ $200/hr | Outcall to your crib OR Delights pickup.~n~~n~~r~100% REAL — TEXT TO BOOK.~s~",
        chat_opening_cstr: c"Hey mamacita ;) Lucky from Delights / Fappages. Ready to get lucky?",
        chat_resp_cstr: c"Book Lucky ($200) — let's hang out!",
        chat_reply_crib_cstr: c"Heading right over to your place now ;)",
        chat_reply_club_cstr: c"Meet me outside Delights Cabaret — I'm already out front.",
    },
    // [3] Andre — `cs_hotel_playboy` (`mr1_asi`, 5 outfits)
    FappagesAd {
        display_name: "Andre",
        display_name_cstr: c"Andre",
        club_name: "Shore Club",
        rate_usd: 300,
        model_key: 0x7412_52EF_7531_1613, // cs_hotel_playboy (@364b010)
        outfit_id: None,
        portrait_tex_id: TEX_MALE_ANDRE,
        badge_tex_id: TEX_APP_ICON_DATING_SMALL,
        pickup_pos: CLUB_SHORE_CLUB_POS,
        pickup_area_name: "Shore Club in Vice City",
        nude_profile: FemaleNudeProfile::lucia_default(),
        headline_cstr: c"ANDRE - 28 (Shore Club) LUXURY HOTEL PLAYBOY & ESCORT",
        subtitle_cstr: c"Shore Club  |  $300/hr  |  VIP Companion  |  Verified",
        body_cstr: c"~g~[BOOK NOW - $300] Press ~INPUT_CELLPHONE_SELECT~ (A / Enter) to Text & Book!~s~~n~~n~~b~FAPPAGES VICE CITY >> MEN >> SHORE CLUB~s~~n~~n~Upscale Vice Beach playboy & VIP companion. Smooth talker in public, completely devoted to your pleasure in private.~n~~n~~y~DONATION:~s~ $300/hr | Private outcall OR Shore Club pickup.~n~~n~~r~DISCREET LADIES ONLY — TEXT TO BOOK.~s~",
        chat_opening_cstr: c"Hey beautiful ;) Andre from Shore Club / Fappages. Looking for a VIP night?",
        chat_resp_cstr: c"Book Andre ($300) — come spend the night!",
        chat_reply_crib_cstr: c"On my way to your place now — leave the door unlocked ;)",
        chat_reply_club_cstr: c"Pull up outside Shore Club — I'll step straight out.",
    },
    // [4] John — `cs_naked_john` (`mr1_cau`, built-in `0xF0B4_20A0` male genitals)
    FappagesAd {
        display_name: "John",
        display_name_cstr: c"John",
        club_name: "Delights Cabaret",
        rate_usd: 150,
        model_key: 0x2A48_446C_69F9_D5FA, // cs_naked_john (@3947010)
        outfit_id: None,
        portrait_tex_id: TEX_MALE_JOHN,
        badge_tex_id: TEX_APP_ICON_DATING_SMALL,
        pickup_pos: CLUB_DELIGHTS_POS,
        pickup_area_name: "Delights Cabaret in Port Gellhorn",
        nude_profile: FemaleNudeProfile::lucia_default(),
        headline_cstr: c"WILD JOHN - 29 (Port Gellhorn) EXHIBITIONIST & FULL SERVICE",
        subtitle_cstr: c"Delights Cabaret  |  $150/hr  |  Outcall / Pickup  |  New Ad",
        body_cstr: c"~g~[BOOK NOW - $150] Press ~INPUT_CELLPHONE_SELECT~ (A / Enter) to Text & Book!~s~~n~~n~~b~FAPPAGES VICE CITY >> MEN >> PORT GELLHORN~s~~n~~n~No shyness, no limits. Ready to drop everything the second I walk through your door.~n~~n~~y~DONATION:~s~ $150/hr | Direct to your crib OR Delights pickup.~n~~n~~r~TEXT TO BOOK.~s~",
        chat_opening_cstr: c"Hey ;) John from Fappages. You ready for zero clothes and zero limits?",
        chat_resp_cstr: c"Book John ($150) — get over here!",
        chat_reply_crib_cstr: c"Already walking up to your place ;)",
        chat_reply_club_cstr: c"I'm waiting outside Delights Cabaret — scoop me up.",
    },
    // [5] Giorgio — `cs_giorgio_gallo` (`mr1_cau`, 22 outfits, built-in `0xF0B4_20A0` male genitals)
    FappagesAd {
        display_name: "Giorgio",
        display_name_cstr: c"Giorgio",
        club_name: "Shore Club",
        rate_usd: 275,
        model_key: 0xFC9A_0835_7559_795F, // cs_giorgio_gallo (@35ce010)
        outfit_id: None,
        portrait_tex_id: TEX_MALE_GIORGIO,
        badge_tex_id: TEX_APP_ICON_DATING_SMALL,
        pickup_pos: CLUB_SHORE_CLUB_POS,
        pickup_area_name: "Shore Club in Vice City",
        nude_profile: FemaleNudeProfile::lucia_default(),
        headline_cstr: c"GIORGIO - 31 (Shore Club) ITALIAN CHARMER - PASSIONATE NIGHTS",
        subtitle_cstr: c"Shore Club  |  $275/hr  |  Incall & Outcall  |  Verified",
        body_cstr: c"~g~[BOOK NOW - $275] Press ~INPUT_CELLPHONE_SELECT~ (A / Enter) to Text & Book!~s~~n~~n~~b~FAPPAGES VICE CITY >> MEN >> SHORE CLUB~s~~n~~n~Old-school Italian charm with a filthy streak. I love taking my time and making sure you finish first.~n~~n~~y~DONATION:~s~ $275/hr | Outcall to your place OR Shore Club pickup.~n~~n~~r~TEXT ONLY.~s~",
        chat_opening_cstr: c"Ciao bella ;) Giorgio from Fappages. Ready to be treated right?",
        chat_resp_cstr: c"Book Giorgio ($275) — come over!",
        chat_reply_crib_cstr: c"On my way to your door right now bella ;)",
        chat_reply_club_cstr: c"Waiting right outside Shore Club for you.",
    },
    // [6] Omar — `cs_omar_dawoud` (`mr1_tan`, 10 outfits, built-in `0x1D30_F999` male genitals)
    FappagesAd {
        display_name: "Omar",
        display_name_cstr: c"Omar",
        club_name: "NINE1NINE",
        rate_usd: 240,
        model_key: 0x8137_9303_F4EC_ADD1, // cs_omar_dawoud (@39b3010)
        outfit_id: None,
        portrait_tex_id: TEX_MALE_OMAR,
        badge_tex_id: TEX_APP_ICON_DATING_SMALL,
        pickup_pos: CLUB_NINE1NINE_POS,
        pickup_area_name: "NINE1NINE in Downtown Vice City",
        nude_profile: FemaleNudeProfile::lucia_default(),
        headline_cstr: c"OMAR - 28 (Downtown) TALL, DARK & HANDSOME VIP ESCORT",
        subtitle_cstr: c"NINE1NINE  |  $240/hr  |  Outcall / Pickup  |  Verified",
        body_cstr: c"~g~[BOOK NOW - $240] Press ~INPUT_CELLPHONE_SELECT~ (A / Enter) to Text & Book!~s~~n~~n~~b~FAPPAGES VICE CITY >> MEN >> DOWNTOWN~s~~n~~n~Tall, charismatic, and always down for late-night Downtown calls. No drama, pure chemistry.~n~~n~~y~DONATION:~s~ $240/hr | Outcall to your crib OR NINE1NINE pickup.~n~~n~~r~DISCREET — TEXT TO BOOK.~s~",
        chat_opening_cstr: c"Hey gorgeous ;) Omar from Fappages. Free for a private night?",
        chat_resp_cstr: c"Book Omar ($240) — let's link up!",
        chat_reply_crib_cstr: c"Heading over to your crib now ;)",
        chat_reply_club_cstr: c"Come grab me outside NINE1NINE Downtown.",
    },
    // [7] Juicy — `cs_sweat_juicy` (`mr1_cau`, 5 outfits, built-in `0xF0B4_20A0` male genitals)
    FappagesAd {
        display_name: "Juicy",
        display_name_cstr: c"Juicy",
        club_name: "The Jack of Hearts",
        rate_usd: 175,
        model_key: 0x866A_F8FD_D10E_B866, // cs_sweat_juicy (@3bb7010)
        outfit_id: None,
        portrait_tex_id: TEX_MALE_JUICY,
        badge_tex_id: TEX_APP_ICON_DATING_SMALL,
        pickup_pos: CLUB_JACK_OF_HEARTS_POS,
        pickup_area_name: "The Jack of Hearts in Crosstown",
        nude_profile: FemaleNudeProfile::lucia_default(),
        headline_cstr: c"SWEAT JUICY - 26 (Crosstown) ALL NIGHT PARTY BOY",
        subtitle_cstr: c"The Jack of Hearts  |  $175/hr  |  Outcall / Pickup  |  New Ad",
        body_cstr: c"~g~[BOOK NOW - $175] Press ~INPUT_CELLPHONE_SELECT~ (A / Enter) to Text & Book!~s~~n~~n~~b~FAPPAGES VICE CITY >> MEN >> CROSSTOWN~s~~n~~n~High energy, zero inhibitions, and ready to go all night. Catch me outside Jack of Hearts or invite me straight to your place.~n~~n~~y~DONATION:~s~ $175/hr | Crosstown pickup OR outcall.~n~~n~~r~TEXT ONLY.~s~",
        chat_opening_cstr: c"Yo sexy ;) Juicy from Fappages. Ready to turn up tonight?",
        chat_resp_cstr: c"Book Juicy ($175) — come through!",
        chat_reply_crib_cstr: c"Pulling up to your crib right now ;)",
        chat_reply_club_cstr: c"I'm outside Jack of Hearts Crosstown — swing by.",
    },
    // [8] TipDollaz — `cs_dj_tipdollaz` (`mr1_afr`, 8 outfits)
    FappagesAd {
        display_name: "TipDollaz",
        display_name_cstr: c"TipDollaz",
        club_name: "The Jack of Hearts",
        rate_usd: 325,
        model_key: 0xBB81_32D8_0F85_861B, // cs_dj_tipdollaz (@3461010)
        outfit_id: None,
        portrait_tex_id: TEX_MALE_TIPDOLLAZ,
        badge_tex_id: TEX_APP_ICON_DATING_SMALL,
        pickup_pos: CLUB_JACK_OF_HEARTS_POS,
        pickup_area_name: "The Jack of Hearts in Crosstown",
        nude_profile: FemaleNudeProfile::lucia_default(),
        headline_cstr: c"DJ TIPDOLLAZ - 29 (Crosstown) VIP AFTERHOURS COMPANION",
        subtitle_cstr: c"The Jack of Hearts  |  $325/hr  |  VIP Afterhours  |  Verified",
        body_cstr: c"~g~[BOOK NOW - $325] Press ~INPUT_CELLPHONE_SELECT~ (A / Enter) to Text & Book!~s~~n~~n~~b~FAPPAGES VICE CITY >> MEN >> CROSSTOWN~s~~n~~n~Club DJ & VIP afterhours specialist. When the booth shuts down, the real party starts at your place.~n~~n~~y~DONATION:~s~ $325/hr | Private outcall OR Jack of Hearts pickup.~n~~n~~r~VIP ONLY — TEXT TO BOOK.~s~",
        chat_opening_cstr: c"What's good shawty ;) TipDollaz from Jack of Hearts. Ready for afterhours?",
        chat_resp_cstr: c"Book TipDollaz ($325) — slide through!",
        chat_reply_crib_cstr: c"Leaving the booth now — headed straight to your crib ;)",
        chat_reply_club_cstr: c"Scoop me outside Jack of Hearts Crosstown.",
    },
    // [9] Rocco — `cs_delights_bouncer` (`mr1_cau`, 2 outfits)
    FappagesAd {
        display_name: "Rocco",
        display_name_cstr: c"Rocco",
        club_name: "Delights Cabaret",
        rate_usd: 180,
        model_key: 0x96D9_2D9F_2D39_D637, // cs_delights_bouncer (@3417010)
        outfit_id: None,
        portrait_tex_id: TEX_MALE_ROCCO,
        badge_tex_id: TEX_APP_ICON_DATING_SMALL,
        pickup_pos: CLUB_DELIGHTS_POS,
        pickup_area_name: "Delights Cabaret in Port Gellhorn",
        nude_profile: FemaleNudeProfile::lucia_default(),
        headline_cstr: c"ROCCO - 33 (Port Gellhorn) BIG CLUB BOUNCER - ROUGH & READY",
        subtitle_cstr: c"Delights Cabaret  |  $180/hr  |  Outcall / Pickup  |  Verified",
        body_cstr: c"~g~[BOOK NOW - $180] Press ~INPUT_CELLPHONE_SELECT~ (A / Enter) to Text & Book!~s~~n~~n~~b~FAPPAGES VICE CITY >> MEN >> PORT GELLHORN~s~~n~~n~6'3\" Delights Cabaret head bouncer off the clock. Strong enough to pick you up against any wall.~n~~n~~y~DONATION:~s~ $180/hr | Outcall to your crib OR Delights pickup.~n~~n~~r~TEXT TO BOOK.~s~",
        chat_opening_cstr: c"Hey ;) Rocco from Delights. Shift just ended — want some big company?",
        chat_resp_cstr: c"Book Rocco ($180) — come over!",
        chat_reply_crib_cstr: c"Headed right up to your place now ;)",
        chat_reply_club_cstr: c"I'm out front of Delights Cabaret — pull up.",
    },
];

const FAPPAGES_MALE_NUDE_PROFILES: [MaleNudeProfile; AD_COUNT] = [
    MaleNudeProfile::tan_latino(),  // [0] Mario
    MaleNudeProfile::caucasian(),   // [1] Lance
    MaleNudeProfile::tan_latino(),  // [2] Lucky
    MaleNudeProfile::fair_asian(),  // [3] Andre
    MaleNudeProfile::caucasian(),   // [4] John
    MaleNudeProfile::caucasian(),   // [5] Giorgio
    MaleNudeProfile::tan_latino(),  // [6] Omar
    MaleNudeProfile::caucasian(),   // [7] Juicy
    MaleNudeProfile::deep_brown(),  // [8] TipDollaz
    MaleNudeProfile::caucasian(),   // [9] Rocco
];

static LUCIA_MODE: AtomicBool = AtomicBool::new(false);

#[inline]
pub fn is_lucia_mode() -> bool {
    LUCIA_MODE.load(Ordering::Acquire)
}

#[inline]
pub fn active_ads() -> &'static [FappagesAd; AD_COUNT] {
    if is_lucia_mode() {
        &FAPPAGES_MALE_ADS
    } else {
        &FAPPAGES_ADS
    }
}

pub fn active_ad_to_companion_spec(idx: usize) -> CompanionSpec {
    let i = idx.min(AD_COUNT - 1);
    let lucia = is_lucia_mode();
    let ad = if lucia { &FAPPAGES_MALE_ADS[i] } else { &FAPPAGES_ADS[i] };
    let mut spec = ad.to_companion_spec(i);
    if lucia {
        spec.male_nude_profile = Some(FAPPAGES_MALE_NUDE_PROFILES[i]);
    }
    spec
}

// =================================================================================================
// DataModel Hashes & Transitions (Verified Against `data.rpf/7586dd004de05e68.rpf`)
// =================================================================================================

// Native `UiHomeScreenApp` + `app_tile` hashes (verified in `data.rpf/7586dd004de05e68.rpf/f1a2138fa194fa06.zmt`)
pub const HASH_UI_HOMESCREEN_APP: u32 = 0x5AF9_E133; // CS_JOAAT("UiHomeScreenApp")
pub const HASH_HOMESCREEN_DYNAMIC_APP_LIST: u32 = 0x5BB4_C195; // CS_JOAAT("_homeScreenDynamicAppList")
const HASH_FOCUSED_APP_LABEL: u32 = 0xD1DD_B326; // CS_JOAAT("_appHomeScreenFocusedAppLabel") -> TXT_AppName.Text
const HASH_SHOW_APP_NAME: u32 = 0xFC9C_5015; // CS_JOAAT("_showAppName") -> GRD_AppName.Visible
const HASH_CELLPHONE_APP_ID: u32 = 0x6F05_0917; // CS_JOAAT("_cellphoneAppId")
const HASH_APP_TILED_TEX_ID: u32 = 0xB650_AEA9; // CS_JOAAT("_appTiledTextureId")
const HASH_IS_APP_ENABLED: u32 = 0xEA35_08CA; // CS_JOAAT("_isAppEnabled")
const HASH_NOTIFICATION_VISIBLE: u32 = 0xF43E_B017; // CS_JOAAT("_notificationVisible")
const HASH_TRIGGER_PULSE_ANIM: u32 = 0x5FEF_3696; // CS_JOAAT("_triggerPulseAnimation")

// Native `UiNewsApp` + card prefab hashes
pub const HASH_UI_NEWS_APP: u32 = 0x004B_2A23; // CS_JOAAT("UiNewsApp")
const HASH_ENABLE_INPUTS: u32 = 0x7199_36F2; // CS_JOAAT("_enableInputs")
const HASH_BACK_PROMPT_TEXT_LABEL: u32 = 0x4B77_7F51; // CS_JOAAT("_backPromptTextLabel")
const HASH_ITEM_SOURCE_ARTICLES_LIST: u32 = 0x7D3D_3FE8; // CS_JOAAT("_itemSourceArticlesList")
const HASH_DETAILS_HEADER_TEXT: u32 = 0x064C_47EE; // CS_JOAAT("_detailsViewHeaderText")
const HASH_DETAILS_IMAGE_TILED_TEX_ID: u32 = 0x6381_3DF3; // CS_JOAAT("_detailsViewImageTiledTextureId")
const HASH_DETAILS_IMAGE_TXD: u32 = 0x1C18_E18E; // CS_JOAAT("_detailsViewImageTxd")
const HASH_DETAILS_IMAGE_TXN: u32 = 0x6204_ED65; // CS_JOAAT("_detailsViewImageTxn")
const HASH_DETAILS_AUTHOR_TILED_TEX_ID: u32 = 0x17B2_B570; // CS_JOAAT("_detailsViewAuthorTiledTextureId")
const HASH_DETAILS_AUTHOR_TXD: u32 = 0xC3C3_5B98; // CS_JOAAT("_detailsViewAuthorTxd")
const HASH_DETAILS_AUTHOR_TXN: u32 = 0x3495_3D3E; // CS_JOAAT("_detailsViewAuthorTxn")
const HASH_DETAILS_AUTHOR_NAME: u32 = 0x6385_5DFE; // CS_JOAAT("_detailsViewAuthorName")
const HASH_DETAILS_BODY_TEXT: u32 = 0x14BB_4C66; // CS_JOAAT("_detailsViewBodyText")

// Card item fields (`hero_article_card_list_item` & `article_card_list_item`)
const HASH_UNIQUE_ID: u32 = 0xD9C6_9813; // CS_JOAAT("_uniqueId")
const HASH_HEADER_TEXT: u32 = 0x4843_DBB2; // CS_JOAAT("_headerText")
const HASH_AUTHOR_NAME: u32 = 0x301D_B532; // CS_JOAAT("_authorName")
const HASH_IMAGE_TILED_TEX_ID: u32 = 0x5FF9_2560; // CS_JOAAT("_imageTiledTextureId")
const HASH_AUTHOR_TILED_TEX_ID: u32 = 0xFCAB_0136; // CS_JOAAT("_authorTiledTextureId")

// Our registered DataModel root & embedded `PAR_TYPE_STRUCT` children
pub const HASH_ROOT_FAPPAGES: u32 = 0x14B8_E63B; // CS_JOAAT("FappagesRoot")
const HASH_STRUCT_HOME_TILE: u32 = 0x5F41_CBF5; // CS_JOAAT("FappagesHomeTile")
const HASH_STRUCT_HOME_BANNER: u32 = 0xD325_43D6; // CS_JOAAT("FappagesHomeBanner")
const HASH_STRUCT_NEWS_APP: u32 = 0xF6F9_8BC7; // CS_JOAAT("FappagesNewsApp")
const HASH_STRUCT_AD_ITEM: u32 = 0x03C4_F75D; // CS_JOAAT("FappagesAdItem")

pub const HASH_FIELD_HOME_TILE: u32 = 0xE677_E183; // CS_JOAAT("_homeTile")
const HASH_FIELD_NEWS: u32 = 0x0B1F_5B0A; // CS_JOAAT("_news")
const HASH_FIELD_ADS: [u32; AD_COUNT] = [
    0xD8BF_F336, // CS_JOAAT("_ad0")
    0xE455_8A61, // CS_JOAAT("_ad1")
    0xF3EB_298C, // CS_JOAAT("_ad2")
    0x05C2_CD3B, // CS_JOAAT("_ad3")
    0xA77E_8FA8, // CS_JOAAT("_ad4")
    0x959F_EBEB, // CS_JOAAT("_ad5")
    0x77CE_B049, // CS_JOAAT("_ad6")
    0x6E45_9D37, // CS_JOAAT("_ad7")
    0x5C9A_F9E2, // CS_JOAAT("_ad8")
    0x4282_C5B2, // CS_JOAAT("_ad9")
];

// `TypeConverter` prefab keys on `app_news_main` (`atHashString` CI-JOAAT)
const HASH_TPL_BREAKING_NEWS_CI: u32 = 0x5CD4_C78B; // CI_JOAAT("BreakingNews")
const HASH_TPL_STANDARD_CI: u32 = 0xBCF0_3FC1; // CI_JOAAT("Standard")

// Native `DATING` app ID (`CI_JOAAT("DATING") = 0x8E8B_4A97`): uniquely identifies our injected 11th
// home screen tile; `hook_ui_datamodel_push_prop` (`0x14100AE30`) natively drives `TXT_AppName` ->
// `"Fappages"` and `GRD_AppName.Visible` -> `true` whenever this tile is focused (KB+M & Controller).
pub const FAPPAGES_APP_ID: u32 = 0x8E8B_4A97; // CI_JOAAT("DATING")
pub const FAPPAGES_AD_ID_BASE: u32 = 0x4641_5000; // "FAP\0" + idx (0..9)

// Cellphone `UIScriptEvent` & transition hashes
const EV_TYPE_ITEM_FOCUSED: u32 = 0x9847_50E7;
const EV_TYPE_ITEM_SELECTED: u32 = 0xB841_988C;
const EV_LAUNCH_FOCUSED_CI: u32 = 0xE15D_E0A1; // CI_JOAAT("LaunchFocusedApp")
const EV_LAUNCH_FOCUSED_CS: u32 = 0x9C7D_AD63; // CS_JOAAT("LaunchFocusedApp")
const EV_ACCEPT_CI: u32 = 0x5DAF_DC72;
const EV_ACCEPT_CS: u32 = 0xA67A_ED64;
const EV_EXIT_CI: u32 = 0x728E_4B44;
const EV_EXIT_CS: u32 = 0xBF6F_79CF;
const EV_TEMP_EXIT_CI: u32 = 0xDE4D_21CB;
const EV_TEMP_EXIT_CS: u32 = 0x15CA_731E;

const TRANS_TO_APP_NEWS: u32 = 0xC2B1_577A; // to_app_news
const TRANS_TO_NEWS_ARTICLE: u32 = 0xA7AF_70D9; // to_news_article_screen
/// Verified LinkMap key on `app_news_article` (`5d58d8dc34965439.zmt`): `back` -> `to_news_main`.
const TRANS_ARTICLE_BACK: u32 = 0x3741_8674; // back
const TRANS_EXIT_APP: u32 = 0xF3D4_D121; // exit_app

// Stock labels overridden ONLY while Fappages is open (restored to `None` on close!).
const STOCK_LABEL_BREAKING_NEWS: u32 = 0xFFAF_9F30; // CI_JOAAT("BREAKING_NEWS")
const STOCK_LABEL_CAF_GOBACK: u32 = 0xE82B_A0B6; // CI_JOAAT("CAF_GOBACK")

// Disjoint custom label hash range (`0xBEBE_5300..53FF`)
const TXT_FAPPAGES_APP_NAME: u32 = 0xBEBE_5300;
const TXT_FAPPAGES_BACK: u32 = 0xBEBE_5301;
const TXT_AD_NAME_BASE: u32 = 0xBEBE_5310;
const TXT_AD_HEADLINE_BASE: u32 = 0xBEBE_5320;
const TXT_AD_SUBTITLE_BASE: u32 = 0xBEBE_5330;
const TXT_AD_BODY_BASE: u32 = 0xBEBE_5340;

const PAR_TYPE_BOOL: u8 = 0x00;
const PAR_TYPE_INT32: u8 = 0x05;
const PAR_TYPE_STRING: u8 = 0x0B;
const PAR_TYPE_STRUCT: u8 = 0x0C;
const PAR_STR_SUBTYPE_HASH32: u8 = 0x07;
const PAR_STR_SUBTYPE_HASH64: u8 = 0x0E;
const PAR_STRUCT_SUBTYPE_EMBEDDED: u8 = 0x00;

// =================================================================================================
// Runtime State
// =================================================================================================

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FappagesView {
    Closed = 0,
    Feed = 1,
    AdDetail = 2,
}

pub static ORIG_UI_DATAMODEL_PUSH_PROP: AtomicUsize = AtomicUsize::new(0);

static ENABLED: AtomicBool = AtomicBool::new(true);
static UNLOCKED_CACHED: AtomicBool = AtomicBool::new(false);
static REGISTERED: AtomicBool = AtomicBool::new(false);
static REGISTERING: AtomicBool = AtomicBool::new(false);
static LOGGED_REG_FAIL: AtomicBool = AtomicBool::new(false);
static BANNER_PROPS_READY: AtomicBool = AtomicBool::new(false);
static PAIR_HS_LABEL_SUB: AtomicU32 = AtomicU32::new(0);
static PAIR_HS_SHOW_SUB: AtomicU32 = AtomicU32::new(0);
static LOGGED_BANNER_PUSHES: AtomicU32 = AtomicU32::new(0);

static TILE_FOCUSED: AtomicBool = AtomicBool::new(false);
static CUSTOM_BANNER_LABEL: AtomicU32 = AtomicU32::new(0);
static VIEW_STATE: AtomicU8 = AtomicU8::new(FappagesView::Closed as u8);
static FOCUSED_AD_IDX: AtomicI32 = AtomicI32::new(0);
static ACTIVE_AD_IDX: AtomicI32 = AtomicI32::new(0);
static PENDING_DETAILS_NOTIFY: AtomicBool = AtomicBool::new(false);
static FAPPAGES_PROMPT_SHOWN: AtomicBool = AtomicBool::new(false);
static AD_OPENED_AT_MS: AtomicU64 = AtomicU64::new(0);
static BACK_RETURNED_AT_MS: AtomicU64 = AtomicU64::new(0);
static BOOK_INPUT_ARMED: AtomicBool = AtomicBool::new(false);
static LOGGED_REDIRECTS: AtomicU32 = AtomicU32::new(0);

// =================================================================================================
// `rage::parStructure` + `rage::fwuiDynamicList` ABI (Verified Against `game_scarlett_master.exe`)
// =================================================================================================

#[repr(C, packed)]
#[derive(Copy, Clone)]
struct ParMemberSimpleData {
    extra_attributes: u64,
    extra_data: u64,
    offset: u64,
    name_hash: u32,
    par_type: u8,
    par_subtype: u8,
    flags: u16,
    visit_flags: u16,
    extra_flags: u16,
    init_value: f64,
}

impl ParMemberSimpleData {
    const fn new(name_hash: u32, par_type: u8, init_value: f64) -> Self {
        Self {
            extra_attributes: 0,
            extra_data: 0,
            offset: 0,
            name_hash,
            par_type,
            par_subtype: 0,
            flags: 0x0001,
            visit_flags: 0xFFFF,
            extra_flags: 0,
            init_value,
        }
    }
}

#[repr(C, packed)]
#[derive(Copy, Clone)]
struct ParMemberStringData {
    extra_attributes: u64,
    extra_data: u64,
    offset: u64,
    name_hash: u32,
    par_type: u8,
    par_subtype: u8,
    flags: u16,
    visit_flags: u16,
    extra_flags: u16,
    max_len: u32,
}

impl ParMemberStringData {
    const fn new(name_hash: u32, par_subtype: u8, extra_flags: u16) -> Self {
        Self {
            extra_attributes: 0,
            extra_data: 0,
            offset: 0,
            name_hash,
            par_type: PAR_TYPE_STRING,
            par_subtype,
            flags: 0x0001,
            visit_flags: 0xFFFF,
            extra_flags,
            max_len: 0,
        }
    }
}

#[repr(C, packed)]
#[derive(Copy, Clone)]
struct ParMemberStructData {
    extra_attributes: u64,
    extra_data: u64,
    offset: u64,
    name_hash: u32,
    par_type: u8,
    par_subtype: u8,
    flags: u16,
    visit_flags: u16,
    extra_flags: u16,
    structure_ptr: u64,
    _reserved: [u8; 20],
}

impl ParMemberStructData {
    const fn new_embedded(name_hash: u32) -> Self {
        Self {
            extra_attributes: 0,
            extra_data: 0,
            offset: 0,
            name_hash,
            par_type: PAR_TYPE_STRUCT,
            par_subtype: PAR_STRUCT_SUBTYPE_EMBEDDED,
            flags: 0x0001,
            visit_flags: 0xFFFF,
            extra_flags: 0,
            structure_ptr: 0,
            _reserved: [0u8; 20],
        }
    }
}

#[repr(C, packed)]
struct ParStructureStaticData<const N: usize> {
    par_struct: usize,
    blob_ptr: usize,
    struct_name_hash: u32,
    struct_size: u32,
    flags: u16,
    member_offsets: [u32; N],
}

#[repr(C, align(8))]
struct DynamicListStorage {
    raw: [u8; 0x138],
}

#[repr(C, align(8))]
struct UiDataModelPathBuf {
    span_ptr: usize,
    span_len: usize,
    hashes: [u32; 48],
    count: i32,
    _pad: i32,
}

impl UiDataModelPathBuf {
    fn pair(h0: u32, h1: u32) -> Self {
        let mut hashes = [0u32; 48];
        hashes[0] = h0;
        hashes[1] = h1;
        Self {
            span_ptr: 0,
            span_len: 2,
            hashes,
            count: 2,
            _pad: 0,
        }
    }

    #[inline]
    fn fix_span_ptr(&mut self) {
        self.span_ptr = self.hashes.as_ptr() as usize;
    }
}

#[repr(C, align(8))]
struct PathDataContext {
    vtable: usize,
    refcount: u32,
    _pad: u32,
    path: UiDataModelPathBuf,
}

#[repr(C, align(8))]
struct UiItemDesc {
    _unused: [usize; 3],
    data_context: usize,
    template_hash: u32,
    _pad: u32,
    is_selected: u8,
    _pad2: [u8; 7],
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
struct SharedPtr16 {
    ptr: usize,
    ctrl: usize,
}

struct SyncCell<T>(UnsafeCell<T>);
unsafe impl<T> Sync for SyncCell<T> {}
impl<T> SyncCell<T> {
    const fn new(v: T) -> Self {
        Self(UnsafeCell::new(v))
    }
    #[inline]
    fn get(&self) -> *mut T {
        self.0.get()
    }
}

// --- DataModel C++ structs ---

#[repr(C, align(8))]
#[derive(Copy, Clone)]
struct HomeTileData {
    cellphone_app_id: u32,
    is_app_enabled: i32,
    app_tiled_tex_id: u64,
    notification_visible: u8,
    trigger_pulse_anim: u8,
    _pad: [u8; 6],
}

/// Backing values for `BANNER_LABEL_PROP` / `BANNER_SHOW_PROP` (`CParDataModelProperty` stand-ins
/// swapped into `UIDataModel::PushPropertyToTarget` `0x14100AE30` strictly while Fappages is focused).
#[repr(C, align(8))]
#[derive(Copy, Clone)]
struct HomeBannerData {
    focused_app_label: u32,
    show_app_name: u8,
    _pad: [u8; 3],
}

/// Minimal `CParDataModelProperty` (`vtable 0x1461AB1B0`, `GetSize() = 0x128` @ `0x1422E99A0`).
/// `CParDataModelProperty::CopyFrom` (`0x14100AEC0 -> 0x14100B0C0`) reads strictly `vtable[10..=13]`
/// (`+0x50`..`+0x68`), which access only `+0xF8` (`parMember*`) and `+0x100` (`data_ptr`).
#[repr(C, align(8))]
struct CParDataModelPropStub {
    vtable: usize,
    _pad0: [u8; 0xF0],
    par_member: usize,
    data_ptr: usize,
    _pad1: [u8; 0x20],
}

impl CParDataModelPropStub {
    const fn zeroed() -> Self {
        Self {
            vtable: 0,
            _pad0: [0u8; 0xF0],
            par_member: 0,
            data_ptr: 0,
            _pad1: [0u8; 0x20],
        }
    }
}

#[repr(C, packed)]
struct HomeBannerBlob {
    blob_flags: u8,
    member_count: u16,
    rel_offsets: [u16; 2],
    m_focused_label: ParMemberStringData,
    m_show_app_name: ParMemberSimpleData,
}

impl HomeBannerBlob {
    const fn new() -> Self {
        Self {
            blob_flags: 0,
            member_count: 2,
            rel_offsets: [
                core::mem::offset_of!(Self, m_focused_label) as u16,
                core::mem::offset_of!(Self, m_show_app_name) as u16,
            ],
            m_focused_label: ParMemberStringData::new(HASH_FOCUSED_APP_LABEL, PAR_STR_SUBTYPE_HASH32, 0x0000),
            m_show_app_name: ParMemberSimpleData::new(HASH_SHOW_APP_NAME, PAR_TYPE_BOOL, 1.0),
        }
    }
}

#[repr(C, align(8))]
#[derive(Copy, Clone)]
struct AdItemData {
    unique_id: u32,
    header_text: u32,
    author_name: u32,
    _pad: u32,
    image_tiled_tex_id: u64,
    author_tiled_tex_id: u64,
}

#[repr(C, align(8))]
struct NewsAppData {
    enable_inputs: u8,
    _pad: [u8; 3],
    back_prompt_text_label: u32,
    details_header_text: u32,
    details_image_txn: u32,
    details_author_txn: u32,
    details_author_name: u32,
    details_body_text: u32,
    _pad2: u32,
    details_image_tiled_tex_id: u64,
    details_image_txd: u64,
    details_author_tiled_tex_id: u64,
    details_author_txd: u64,
    articles_list: DynamicListStorage,
}

#[repr(C, align(8))]
struct FappagesRootData {
    home_tile: HomeTileData,
    news: NewsAppData,
    ads: [AdItemData; AD_COUNT],
}

// --- Packed `parStructure` member blobs ---

#[repr(C, packed)]
struct HomeTileBlob {
    blob_flags: u8,
    member_count: u16,
    rel_offsets: [u16; 5],
    m_app_id: ParMemberStringData,
    m_tex_id: ParMemberStringData,
    m_enabled: ParMemberSimpleData,
    m_notif: ParMemberSimpleData,
    m_pulse: ParMemberSimpleData,
}

impl HomeTileBlob {
    const fn new() -> Self {
        Self {
            blob_flags: 0,
            member_count: 5,
            rel_offsets: [
                core::mem::offset_of!(Self, m_app_id) as u16,
                core::mem::offset_of!(Self, m_tex_id) as u16,
                core::mem::offset_of!(Self, m_enabled) as u16,
                core::mem::offset_of!(Self, m_notif) as u16,
                core::mem::offset_of!(Self, m_pulse) as u16,
            ],
            m_app_id: ParMemberStringData::new(HASH_CELLPHONE_APP_ID, PAR_STR_SUBTYPE_HASH32, 0x0000),
            m_tex_id: ParMemberStringData::new(HASH_APP_TILED_TEX_ID, PAR_STR_SUBTYPE_HASH64, 0x0002),
            m_enabled: ParMemberSimpleData::new(HASH_IS_APP_ENABLED, PAR_TYPE_INT32, 1.0),
            m_notif: ParMemberSimpleData::new(HASH_NOTIFICATION_VISIBLE, PAR_TYPE_BOOL, 0.0),
            m_pulse: ParMemberSimpleData::new(HASH_TRIGGER_PULSE_ANIM, PAR_TYPE_BOOL, 0.0),
        }
    }
}

#[repr(C, packed)]
struct AdItemBlob {
    blob_flags: u8,
    member_count: u16,
    rel_offsets: [u16; 5],
    m_unique_id: ParMemberStringData,
    m_header: ParMemberStringData,
    m_author: ParMemberStringData,
    m_img_tex: ParMemberStringData,
    m_author_tex: ParMemberStringData,
}

impl AdItemBlob {
    const fn new() -> Self {
        Self {
            blob_flags: 0,
            member_count: 5,
            rel_offsets: [
                core::mem::offset_of!(Self, m_unique_id) as u16,
                core::mem::offset_of!(Self, m_header) as u16,
                core::mem::offset_of!(Self, m_author) as u16,
                core::mem::offset_of!(Self, m_img_tex) as u16,
                core::mem::offset_of!(Self, m_author_tex) as u16,
            ],
            m_unique_id: ParMemberStringData::new(HASH_UNIQUE_ID, PAR_STR_SUBTYPE_HASH32, 0x0000),
            m_header: ParMemberStringData::new(HASH_HEADER_TEXT, PAR_STR_SUBTYPE_HASH32, 0x0000),
            m_author: ParMemberStringData::new(HASH_AUTHOR_NAME, PAR_STR_SUBTYPE_HASH32, 0x0000),
            m_img_tex: ParMemberStringData::new(HASH_IMAGE_TILED_TEX_ID, PAR_STR_SUBTYPE_HASH64, 0x0002),
            m_author_tex: ParMemberStringData::new(HASH_AUTHOR_TILED_TEX_ID, PAR_STR_SUBTYPE_HASH64, 0x0002),
        }
    }
}

#[repr(C, packed)]
struct NewsAppBlob {
    blob_flags: u8,
    member_count: u16,
    rel_offsets: [u16; 12],
    m_enable_inputs: ParMemberSimpleData,
    m_back_prompt: ParMemberStringData,
    m_details_header: ParMemberStringData,
    m_details_img_tex: ParMemberStringData,
    m_details_img_txd: ParMemberStringData,
    m_details_img_txn: ParMemberStringData,
    m_details_author_tex: ParMemberStringData,
    m_details_author_txd: ParMemberStringData,
    m_details_author_txn: ParMemberStringData,
    m_details_author_name: ParMemberStringData,
    m_details_body: ParMemberStringData,
    m_articles_list: ParMemberStructData,
}

impl NewsAppBlob {
    const fn new() -> Self {
        Self {
            blob_flags: 0,
            member_count: 12,
            rel_offsets: [
                core::mem::offset_of!(Self, m_enable_inputs) as u16,
                core::mem::offset_of!(Self, m_back_prompt) as u16,
                core::mem::offset_of!(Self, m_details_header) as u16,
                core::mem::offset_of!(Self, m_details_img_tex) as u16,
                core::mem::offset_of!(Self, m_details_img_txd) as u16,
                core::mem::offset_of!(Self, m_details_img_txn) as u16,
                core::mem::offset_of!(Self, m_details_author_tex) as u16,
                core::mem::offset_of!(Self, m_details_author_txd) as u16,
                core::mem::offset_of!(Self, m_details_author_txn) as u16,
                core::mem::offset_of!(Self, m_details_author_name) as u16,
                core::mem::offset_of!(Self, m_details_body) as u16,
                core::mem::offset_of!(Self, m_articles_list) as u16,
            ],
            m_enable_inputs: ParMemberSimpleData::new(HASH_ENABLE_INPUTS, PAR_TYPE_BOOL, 1.0),
            m_back_prompt: ParMemberStringData::new(HASH_BACK_PROMPT_TEXT_LABEL, PAR_STR_SUBTYPE_HASH32, 0x0000),
            m_details_header: ParMemberStringData::new(HASH_DETAILS_HEADER_TEXT, PAR_STR_SUBTYPE_HASH32, 0x0000),
            m_details_img_tex: ParMemberStringData::new(HASH_DETAILS_IMAGE_TILED_TEX_ID, PAR_STR_SUBTYPE_HASH64, 0x0002),
            m_details_img_txd: ParMemberStringData::new(HASH_DETAILS_IMAGE_TXD, PAR_STR_SUBTYPE_HASH64, 0x0002),
            m_details_img_txn: ParMemberStringData::new(HASH_DETAILS_IMAGE_TXN, PAR_STR_SUBTYPE_HASH32, 0x0000),
            m_details_author_tex: ParMemberStringData::new(HASH_DETAILS_AUTHOR_TILED_TEX_ID, PAR_STR_SUBTYPE_HASH64, 0x0002),
            m_details_author_txd: ParMemberStringData::new(HASH_DETAILS_AUTHOR_TXD, PAR_STR_SUBTYPE_HASH64, 0x0002),
            m_details_author_txn: ParMemberStringData::new(HASH_DETAILS_AUTHOR_TXN, PAR_STR_SUBTYPE_HASH32, 0x0000),
            m_details_author_name: ParMemberStringData::new(HASH_DETAILS_AUTHOR_NAME, PAR_STR_SUBTYPE_HASH32, 0x0000),
            m_details_body: ParMemberStringData::new(HASH_DETAILS_BODY_TEXT, PAR_STR_SUBTYPE_HASH32, 0x0000),
            m_articles_list: ParMemberStructData::new_embedded(HASH_ITEM_SOURCE_ARTICLES_LIST),
        }
    }
}

#[repr(C, packed)]
struct FappagesRootBlob {
    blob_flags: u8,
    member_count: u16,
    rel_offsets: [u16; 12],
    m_home_tile: ParMemberStructData,
    m_news: ParMemberStructData,
    m_ad0: ParMemberStructData,
    m_ad1: ParMemberStructData,
    m_ad2: ParMemberStructData,
    m_ad3: ParMemberStructData,
    m_ad4: ParMemberStructData,
    m_ad5: ParMemberStructData,
    m_ad6: ParMemberStructData,
    m_ad7: ParMemberStructData,
    m_ad8: ParMemberStructData,
    m_ad9: ParMemberStructData,
}

impl FappagesRootBlob {
    const fn new() -> Self {
        Self {
            blob_flags: 0,
            member_count: 12,
            rel_offsets: [
                core::mem::offset_of!(Self, m_home_tile) as u16,
                core::mem::offset_of!(Self, m_news) as u16,
                core::mem::offset_of!(Self, m_ad0) as u16,
                core::mem::offset_of!(Self, m_ad1) as u16,
                core::mem::offset_of!(Self, m_ad2) as u16,
                core::mem::offset_of!(Self, m_ad3) as u16,
                core::mem::offset_of!(Self, m_ad4) as u16,
                core::mem::offset_of!(Self, m_ad5) as u16,
                core::mem::offset_of!(Self, m_ad6) as u16,
                core::mem::offset_of!(Self, m_ad7) as u16,
                core::mem::offset_of!(Self, m_ad8) as u16,
                core::mem::offset_of!(Self, m_ad9) as u16,
            ],
            m_home_tile: ParMemberStructData::new_embedded(HASH_FIELD_HOME_TILE),
            m_news: ParMemberStructData::new_embedded(HASH_FIELD_NEWS),
            m_ad0: ParMemberStructData::new_embedded(HASH_FIELD_ADS[0]),
            m_ad1: ParMemberStructData::new_embedded(HASH_FIELD_ADS[1]),
            m_ad2: ParMemberStructData::new_embedded(HASH_FIELD_ADS[2]),
            m_ad3: ParMemberStructData::new_embedded(HASH_FIELD_ADS[3]),
            m_ad4: ParMemberStructData::new_embedded(HASH_FIELD_ADS[4]),
            m_ad5: ParMemberStructData::new_embedded(HASH_FIELD_ADS[5]),
            m_ad6: ParMemberStructData::new_embedded(HASH_FIELD_ADS[6]),
            m_ad7: ParMemberStructData::new_embedded(HASH_FIELD_ADS[7]),
            m_ad8: ParMemberStructData::new_embedded(HASH_FIELD_ADS[8]),
            m_ad9: ParMemberStructData::new_embedded(HASH_FIELD_ADS[9]),
        }
    }
}

const _: () = {
    assert!(core::mem::size_of::<ParMemberSimpleData>() == 44);
    assert!(core::mem::size_of::<ParMemberStringData>() == 40);
    assert!(core::mem::size_of::<ParMemberStructData>() == 64);
    assert!(core::mem::size_of::<DynamicListStorage>() == 0x138);
    assert!(core::mem::size_of::<CParDataModelPropStub>() == 0x128);
    assert!(core::mem::offset_of!(CParDataModelPropStub, par_member) == 0xF8);
    assert!(core::mem::offset_of!(CParDataModelPropStub, data_ptr) == 0x100);
    assert!(core::mem::offset_of!(UiDataModelPathBuf, hashes) == 0x10);
    assert!(core::mem::offset_of!(UiDataModelPathBuf, count) == 0xD0);
    assert!(core::mem::offset_of!(PathDataContext, path) == 0x10);
    assert!(core::mem::offset_of!(UiItemDesc, data_context) == 0x18);
    assert!(core::mem::offset_of!(UiItemDesc, template_hash) == 0x20);
};

// --- Static instances ---

const fn init_ads_data() -> [AdItemData; AD_COUNT] {
    let mut out = [AdItemData {
        unique_id: 0,
        header_text: 0,
        author_name: 0,
        _pad: 0,
        image_tiled_tex_id: 0,
        author_tiled_tex_id: 0,
    }; AD_COUNT];
    let mut i = 0;
    while i < AD_COUNT {
        out[i] = AdItemData {
            unique_id: FAPPAGES_AD_ID_BASE + i as u32,
            header_text: TXT_AD_HEADLINE_BASE + i as u32,
            author_name: TXT_AD_SUBTITLE_BASE + i as u32,
            _pad: 0,
            image_tiled_tex_id: FAPPAGES_ADS[i].portrait_tex_id,
            author_tiled_tex_id: FAPPAGES_ADS[i].badge_tex_id,
        };
        i += 1;
    }
    out
}

static ROOT_DATA: SyncCell<FappagesRootData> = SyncCell::new(FappagesRootData {
    home_tile: HomeTileData {
        cellphone_app_id: FAPPAGES_APP_ID,
        is_app_enabled: 1,
        app_tiled_tex_id: TEX_APP_ICON_FAPPAGES,
        notification_visible: 1,
        trigger_pulse_anim: 0,
        _pad: [0; 6],
    },
    news: NewsAppData {
        enable_inputs: 1,
        _pad: [0; 3],
        back_prompt_text_label: TXT_FAPPAGES_BACK,
        details_header_text: TXT_AD_HEADLINE_BASE,
        details_image_txn: 0,
        details_author_txn: 0,
        details_author_name: TXT_AD_SUBTITLE_BASE,
        details_body_text: TXT_AD_BODY_BASE,
        _pad2: 0,
        details_image_tiled_tex_id: PORTRAIT_PRICILLA,
        details_image_txd: 0,
        details_author_tiled_tex_id: TEX_APP_ICON_DATING_SMALL,
        details_author_txd: 0,
        articles_list: DynamicListStorage { raw: [0u8; 0x138] },
    },
    ads: init_ads_data(),
});

static DYNAMIC_LIST_VTABLE_CLONE: SyncCell<[usize; 24]> = SyncCell::new([0usize; 24]);

static HOME_BANNER_DATA: SyncCell<HomeBannerData> = SyncCell::new(HomeBannerData {
    focused_app_label: TXT_FAPPAGES_APP_NAME,
    show_app_name: 1,
    _pad: [0; 3],
});
static HOME_BANNER_BLOB: SyncCell<HomeBannerBlob> = SyncCell::new(HomeBannerBlob::new());
static HOME_BANNER_STATIC: SyncCell<ParStructureStaticData<2>> = SyncCell::new(ParStructureStaticData {
    par_struct: 0,
    blob_ptr: 0,
    struct_name_hash: HASH_STRUCT_HOME_BANNER,
    struct_size: core::mem::size_of::<HomeBannerData>() as u32,
    flags: 0x0180,
    member_offsets: [
        core::mem::offset_of!(HomeBannerData, focused_app_label) as u32,
        core::mem::offset_of!(HomeBannerData, show_app_name) as u32,
    ],
});
static BANNER_LABEL_PROP: SyncCell<CParDataModelPropStub> = SyncCell::new(CParDataModelPropStub::zeroed());
static BANNER_SHOW_PROP: SyncCell<CParDataModelPropStub> = SyncCell::new(CParDataModelPropStub::zeroed());

static HOME_TILE_BLOB: SyncCell<HomeTileBlob> = SyncCell::new(HomeTileBlob::new());
static AD_ITEM_BLOB: SyncCell<AdItemBlob> = SyncCell::new(AdItemBlob::new());
static NEWS_APP_BLOB: SyncCell<NewsAppBlob> = SyncCell::new(NewsAppBlob::new());
static ROOT_BLOB: SyncCell<FappagesRootBlob> = SyncCell::new(FappagesRootBlob::new());

static HOME_TILE_STATIC: SyncCell<ParStructureStaticData<5>> = SyncCell::new(ParStructureStaticData {
    par_struct: 0,
    blob_ptr: 0,
    struct_name_hash: HASH_STRUCT_HOME_TILE,
    struct_size: core::mem::size_of::<HomeTileData>() as u32,
    flags: 0x0180,
    member_offsets: [
        core::mem::offset_of!(HomeTileData, cellphone_app_id) as u32,
        core::mem::offset_of!(HomeTileData, app_tiled_tex_id) as u32,
        core::mem::offset_of!(HomeTileData, is_app_enabled) as u32,
        core::mem::offset_of!(HomeTileData, notification_visible) as u32,
        core::mem::offset_of!(HomeTileData, trigger_pulse_anim) as u32,
    ],
});

static AD_ITEM_STATIC: SyncCell<ParStructureStaticData<5>> = SyncCell::new(ParStructureStaticData {
    par_struct: 0,
    blob_ptr: 0,
    struct_name_hash: HASH_STRUCT_AD_ITEM,
    struct_size: core::mem::size_of::<AdItemData>() as u32,
    flags: 0x0180,
    member_offsets: [
        core::mem::offset_of!(AdItemData, unique_id) as u32,
        core::mem::offset_of!(AdItemData, header_text) as u32,
        core::mem::offset_of!(AdItemData, author_name) as u32,
        core::mem::offset_of!(AdItemData, image_tiled_tex_id) as u32,
        core::mem::offset_of!(AdItemData, author_tiled_tex_id) as u32,
    ],
});

static NEWS_APP_STATIC: SyncCell<ParStructureStaticData<12>> = SyncCell::new(ParStructureStaticData {
    par_struct: 0,
    blob_ptr: 0,
    struct_name_hash: HASH_STRUCT_NEWS_APP,
    struct_size: core::mem::size_of::<NewsAppData>() as u32,
    flags: 0x0180,
    member_offsets: [
        core::mem::offset_of!(NewsAppData, enable_inputs) as u32,
        core::mem::offset_of!(NewsAppData, back_prompt_text_label) as u32,
        core::mem::offset_of!(NewsAppData, details_header_text) as u32,
        core::mem::offset_of!(NewsAppData, details_image_tiled_tex_id) as u32,
        core::mem::offset_of!(NewsAppData, details_image_txd) as u32,
        core::mem::offset_of!(NewsAppData, details_image_txn) as u32,
        core::mem::offset_of!(NewsAppData, details_author_tiled_tex_id) as u32,
        core::mem::offset_of!(NewsAppData, details_author_txd) as u32,
        core::mem::offset_of!(NewsAppData, details_author_txn) as u32,
        core::mem::offset_of!(NewsAppData, details_author_name) as u32,
        core::mem::offset_of!(NewsAppData, details_body_text) as u32,
        core::mem::offset_of!(NewsAppData, articles_list) as u32,
    ],
});

static ROOT_STATIC: SyncCell<ParStructureStaticData<12>> = SyncCell::new(ParStructureStaticData {
    par_struct: 0,
    blob_ptr: 0,
    struct_name_hash: HASH_ROOT_FAPPAGES,
    struct_size: core::mem::size_of::<FappagesRootData>() as u32,
    flags: 0x0180,
    member_offsets: [
        core::mem::offset_of!(FappagesRootData, home_tile) as u32,
        core::mem::offset_of!(FappagesRootData, news) as u32,
        (core::mem::offset_of!(FappagesRootData, ads) + 0 * core::mem::size_of::<AdItemData>()) as u32,
        (core::mem::offset_of!(FappagesRootData, ads) + 1 * core::mem::size_of::<AdItemData>()) as u32,
        (core::mem::offset_of!(FappagesRootData, ads) + 2 * core::mem::size_of::<AdItemData>()) as u32,
        (core::mem::offset_of!(FappagesRootData, ads) + 3 * core::mem::size_of::<AdItemData>()) as u32,
        (core::mem::offset_of!(FappagesRootData, ads) + 4 * core::mem::size_of::<AdItemData>()) as u32,
        (core::mem::offset_of!(FappagesRootData, ads) + 5 * core::mem::size_of::<AdItemData>()) as u32,
        (core::mem::offset_of!(FappagesRootData, ads) + 6 * core::mem::size_of::<AdItemData>()) as u32,
        (core::mem::offset_of!(FappagesRootData, ads) + 7 * core::mem::size_of::<AdItemData>()) as u32,
        (core::mem::offset_of!(FappagesRootData, ads) + 8 * core::mem::size_of::<AdItemData>()) as u32,
        (core::mem::offset_of!(FappagesRootData, ads) + 9 * core::mem::size_of::<AdItemData>()) as u32,
    ],
});

static OWN_ROOT_SP: SyncCell<SharedPtr16> = SyncCell::new(SharedPtr16 { ptr: 0, ctrl: 0 });

// =================================================================================================
// Public Lifecycle & Labels
// =================================================================================================

pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Release);
    if !on {
        close_fappages_state();
    }
}

#[inline]
pub fn is_enabled() -> bool {
    ENABLED.load(Ordering::Acquire) && crate::is_enabled()
}

#[inline]
pub fn should_expose_fappages() -> bool {
    is_enabled() && UNLOCKED_CACHED.load(Ordering::Acquire)
}

#[inline]
pub fn clear_tile_focus() {
    TILE_FOCUSED.store(false, Ordering::Release);
}

#[inline]
pub fn is_open() -> bool {
    VIEW_STATE.load(Ordering::Acquire) != FappagesView::Closed as u8
}

#[inline]
pub fn wants_book_prompt() -> bool {
    VIEW_STATE.load(Ordering::Acquire) == FappagesView::AdDetail as u8 && is_cellphone_active()
}

#[inline]
pub fn has_prompt_work() -> bool {
    wants_book_prompt() || FAPPAGES_PROMPT_SHOWN.load(Ordering::Acquire)
}

/// Runs safely on GTA 6's script thread under `RVA_NATIVES_LOCK` (`undress.rs::hook_unlock`) to
/// show/hide the native `"Text <Name> to Book ($...)"` `CUiPrompt` (`INPUT_CELLPHONE_SELECT`) on `app_news_article`.
pub fn pump_prompt_script_thread_locked() {
    if let Some(lbl) = active_ad_book_prompt_label() {
        crate::prompt::set_phone_book_prompt(Some(&lbl));
        FAPPAGES_PROMPT_SHOWN.store(true, Ordering::Release);
    } else if FAPPAGES_PROMPT_SHOWN.swap(false, Ordering::AcqRel) {
        if !crate::pester::wants_match_message_prompt() {
            crate::prompt::set_phone_book_prompt(None);
        }
    }
}

/// Release-armed latch for booking on `app_news_article` (works on Xbox, DualSense, and KB+M).
/// Ensures the `A`/`Enter`/click that opened the ad from the feed never immediately double-triggers
/// booking; once all book inputs are released and >= 220ms have elapsed, the next press triggers booking.
pub fn step_book_input(now_ms: u64, any_book_held: bool, any_book_pressed: bool, prompt_triggered: bool) -> bool {
    if !wants_book_prompt() {
        BOOK_INPUT_ARMED.store(false, Ordering::Release);
        return false;
    }
    let opened_at = AD_OPENED_AT_MS.load(Ordering::Acquire);
    if now_ms.saturating_sub(opened_at) < 220 {
        return false;
    }
    if !BOOK_INPUT_ARMED.load(Ordering::Acquire) {
        if !any_book_held {
            BOOK_INPUT_ARMED.store(true, Ordering::Release);
        }
        return false;
    }
    if any_book_pressed || prompt_triggered {
        BOOK_INPUT_ARMED.store(false, Ordering::Release);
        return true;
    }
    false
}

pub fn active_ad_book_prompt_label() -> Option<String> {
    if !wants_book_prompt() {
        return None;
    }
    let idx = ACTIVE_AD_IDX.load(Ordering::Acquire).clamp(0, (AD_COUNT - 1) as i32) as usize;
    let ad = &active_ads()[idx];
    Some(format!("Text {} to Book (${})", ad.display_name, ad.rate_usd))
}

fn sync_roster_for_protagonist(is_lucia: bool) {
    LUCIA_MODE.store(is_lucia, Ordering::Release);
    ACTIVE_AD_IDX.store(0, Ordering::Release);
    let ads = if is_lucia { &FAPPAGES_MALE_ADS } else { &FAPPAGES_ADS };
    for (i, ad) in ads.iter().enumerate() {
        let idx = i as u32;
        bbc_mods::pause_entries::set_label(TXT_AD_NAME_BASE + idx, Some(ad.display_name_cstr));
        bbc_mods::pause_entries::set_label(TXT_AD_HEADLINE_BASE + idx, Some(ad.headline_cstr));
        bbc_mods::pause_entries::set_label(TXT_AD_SUBTITLE_BASE + idx, Some(ad.subtitle_cstr));
        bbc_mods::pause_entries::set_label(TXT_AD_BODY_BASE + idx, Some(ad.body_cstr));
        unsafe {
            let root = &mut *ROOT_DATA.get();
            root.ads[i].image_tiled_tex_id = ad.portrait_tex_id;
            root.ads[i].author_tiled_tex_id = ad.badge_tex_id;
        }
    }
    load_ad_into_details(0);
}

/// Registers all static Fappages Backpage classifieds text labels via `bbc_mods::pause_entries`.
pub fn register_labels() {
    bbc_mods::pause_entries::set_label(TXT_FAPPAGES_APP_NAME, Some(c"Fappages"));
    bbc_mods::pause_entries::set_label(TXT_FAPPAGES_BACK, Some(c"Back"));
    sync_roster_for_protagonist(is_lucia_mode());
}

fn apply_stock_news_overrides(enable: bool) {
    if enable {
        bbc_mods::pause_entries::set_label(
            STOCK_LABEL_BREAKING_NEWS,
            Some(c"SPONSORED  |  TOP AD  |  FAPPAGES VICE CITY"),
        );
        let crumb = if is_lucia_mode() {
            c"Fappages > Vice City > Men"
        } else {
            c"Fappages > Vice City > Escorts"
        };
        bbc_mods::pause_entries::set_label(STOCK_LABEL_CAF_GOBACK, Some(crumb));
    } else {
        bbc_mods::pause_entries::set_label(STOCK_LABEL_BREAKING_NEWS, None);
        bbc_mods::pause_entries::set_label(STOCK_LABEL_CAF_GOBACK, None);
    }
}

fn close_fappages_state() {
    let was_open = VIEW_STATE.swap(FappagesView::Closed as u8, Ordering::AcqRel) != FappagesView::Closed as u8;
    PENDING_DETAILS_NOTIFY.store(false, Ordering::Release);
    if was_open {
        apply_stock_news_overrides(false);
        tracing::info!("intimacy/fappages: closed Fappages -> restored vanilla News labels");
    }
}

// =================================================================================================
// DataModel & `rage::fwuiDynamicList` Registration (Runs Once on GTA 6 UI Thread)
// =================================================================================================

fn get_ui_datamodel_mgr(b: usize) -> Option<usize> {
    let mgr = unsafe { rd::<usize>(b + RVA_UI_DATAMODEL_MGR_PTR)? };
    if !is_valid_ptr(mgr) {
        return None;
    }
    if unsafe { rd::<u8>(mgr + 0x82B10) } != Some(1) {
        return None;
    }
    Some(mgr)
}

unsafe fn register_par_structure<const N: usize>(
    b: usize,
    static_data: *mut ParStructureStaticData<N>,
    blob_ptr: *mut u8,
    rw_attr_ptr: usize,
) -> Option<usize> {
    unsafe {
        let count = core::ptr::read_unaligned(blob_ptr.add(1) as *const u16) as usize;
        debug_assert_eq!(count, N);
        for i in 0..count {
            let rel_off = core::ptr::read_unaligned(blob_ptr.add(3 + i * 2) as *const u16) as usize;
            core::ptr::write_unaligned(blob_ptr.add(rel_off) as *mut u64, rw_attr_ptr as u64);
        }
        core::ptr::write_unaligned(core::ptr::addr_of_mut!((*static_data).blob_ptr), blob_ptr as usize);
    }
    let register_static: unsafe extern "win64" fn(usize, usize) -> usize =
        unsafe { core::mem::transmute(b + RVA_PAR_REGISTER_STATIC) };
    let par_struct = unsafe { register_static(static_data as usize, 0) };
    is_valid_ptr(par_struct).then_some(par_struct)
}

unsafe fn bind_and_register_node(
    b: usize,
    ui_mgr: usize,
    root_hash: u32,
    par_struct: usize,
    cpp_struct: usize,
    own_slot: *mut SharedPtr16,
) -> bool {
    let create_node: unsafe extern "win64" fn(*mut SharedPtr16, *const u32) =
        unsafe { core::mem::transmute(b + RVA_CREATE_PAR_DATAMODEL_NODE) };
    let mut sp = SharedPtr16::default();
    let hash_val = root_hash;
    unsafe { create_node(&mut sp, &hash_val) };
    if !is_valid_ptr(sp.ptr) || !is_valid_ptr(sp.ctrl) {
        return false;
    }

    let bind_node: unsafe extern "win64" fn(usize, usize, usize, u32) =
        unsafe { core::mem::transmute(b + RVA_PAR_DATAMODEL_BIND) };
    unsafe { bind_node(sp.ptr, cpp_struct, par_struct, 0) };
    unsafe { *own_slot = sp };

    let strong_ref = unsafe { &*((sp.ctrl + 8) as *const AtomicI32) };
    strong_ref.fetch_add(1, Ordering::AcqRel);
    let mut sp_iface = SharedPtr16 {
        ptr: sp.ptr + 8,
        ctrl: sp.ctrl,
    };
    let register_root: unsafe extern "win64" fn(usize, *mut SharedPtr16) =
        unsafe { core::mem::transmute(b + RVA_UI_DATAMODEL_REGISTER_ROOT) };
    unsafe { register_root(ui_mgr, &mut sp_iface) };
    true
}

/// Concrete override for `rage::fwuiDynamicList::vtable[4]` (`+0x20`, `PopulateRange`).
/// Binds row 0 to `BreakingNews` (`hero_article_card_list_item`) and rows 1..9 to `Standard`
/// (`article_card_list_item`), each using a 2-element path `[FappagesRoot, _ad{idx}]` so
/// `CParDataModelProperty::vtable[+0x98]` (`GetBindingAccess`) returns `4 (READ_WRITE)`.
unsafe extern "win64" fn fappages_dynamic_list_populate_range(this: usize, start_idx: u32, end_idx: u32) {
    let b = base();
    if b == 0 || !is_valid_ptr(this) {
        return;
    }
    let get_slot: unsafe extern "win64" fn(usize, u32) -> u32 =
        unsafe { core::mem::transmute(b + RVA_DYNAMIC_LIST_GET_SLOT) };
    let set_elem: unsafe extern "win64" fn(usize, u32, u32, *const UiDataModelPathBuf, *const u32) =
        unsafe { core::mem::transmute(b + RVA_DYNAMIC_LIST_SET_ELEMENT) };
    let total = unsafe { rd::<u32>(this + 0x128) }
        .unwrap_or(AD_COUNT as u32)
        .min(AD_COUNT as u32);
    if total == 0 {
        return;
    }

    let populate_one = |idx: u32| {
        let i = idx as usize;
        if i >= AD_COUNT {
            return;
        }
        let slot = unsafe { get_slot(this, idx) };
        if slot == u32::MAX {
            return;
        }
        let mut path = UiDataModelPathBuf::pair(HASH_ROOT_FAPPAGES, HASH_FIELD_ADS[i]);
        path.fix_span_ptr();
        let prefab_hash = if idx == 0 {
            HASH_TPL_BREAKING_NEWS_CI
        } else {
            HASH_TPL_STANDARD_CI
        };
        unsafe { set_elem(this, idx, slot, &path, &prefab_hash) };
    };

    if start_idx < end_idx {
        let clamped_end = end_idx.min(total);
        for idx in start_idx..clamped_end {
            populate_one(idx);
        }
    } else if start_idx != 0 || end_idx != 0 {
        for idx in start_idx..total {
            populate_one(idx);
        }
        for idx in 0..end_idx.min(total) {
            populate_one(idx);
        }
    }
}

unsafe fn init_articles_dynamic_list(b: usize) -> Option<usize> {
    let get_par_struct: unsafe extern "win64" fn() -> usize =
        unsafe { core::mem::transmute(b + RVA_DYNAMIC_LIST_GET_PAR_STRUCT) };
    let dyn_list_par = unsafe { get_par_struct() };
    if !is_valid_ptr(dyn_list_par) {
        tracing::warn!("intimacy/fappages: fwuiDynamicList::GetStaticParStructure returned invalid ptr");
        return None;
    }

    let src_vt = b + RVA_DYNAMIC_LIST_VTABLE;
    let expected_purecall = b + RVA_PURECALL_STUB;
    let actual_slot4 = unsafe { rd::<usize>(src_vt + 4 * 8) }.unwrap_or(0);
    if actual_slot4 != expected_purecall {
        tracing::warn!(
            "intimacy/fappages: ABORTED fwuiDynamicList vtable clone — slot[4]={actual_slot4:#x} != purecall={expected_purecall:#x}"
        );
        return None;
    }
    let clone_vt = DYNAMIC_LIST_VTABLE_CLONE.get();
    unsafe {
        for i in 0..24 {
            (*clone_vt)[i] = rd::<usize>(src_vt + i * 8).unwrap_or(0);
        }
        (*clone_vt)[4] = fappages_dynamic_list_populate_range as *const () as usize;
    }

    let list_ptr = unsafe { core::ptr::addr_of_mut!((*ROOT_DATA.get()).news.articles_list) as usize };
    let ctor: unsafe extern "win64" fn(usize) -> usize =
        unsafe { core::mem::transmute(b + RVA_DYNAMIC_LIST_CTOR) };
    unsafe {
        ctor(list_ptr);
        (list_ptr as *mut usize).write(clone_vt as usize);
    }

    let resize_elems: unsafe extern "win64" fn(usize, u32) =
        unsafe { core::mem::transmute(b + RVA_DYNAMIC_LIST_RESIZE) };
    unsafe { resize_elems(list_ptr + 0x100, AD_COUNT as u32) };

    let elem_count = unsafe { rd::<u32>(list_ptr + 0x104) }.unwrap_or(0);
    let elem_data = unsafe { rd::<usize>(list_ptr + 0x108) }.unwrap_or(0);
    if elem_count != AD_COUNT as u32 || !is_valid_ptr(elem_data) {
        tracing::warn!("intimacy/fappages: fwuiDynamicList ResizeElements failed (count={elem_count}, data={elem_data:#x})");
        return None;
    }

    unsafe {
        ((list_ptr + 0x118) as *mut u32).write(0);
        ((list_ptr + 0x11C) as *mut u32).write(AD_COUNT as u32);
        ((list_ptr + 0x120) as *mut u32).write(0);
        ((list_ptr + 0x124) as *mut u32).write(0);
        ((list_ptr + 0x128) as *mut u32).write(AD_COUNT as u32);
        fappages_dynamic_list_populate_range(list_ptr, 0, AD_COUNT as u32);
    }

    Some(dyn_list_par)
}

pub fn ensure_registered_ui_thread() -> bool {
    if REGISTERED.load(Ordering::Acquire) {
        return true;
    }
    let b = base();
    if b == 0 {
        return false;
    }
    let Some(ui_mgr) = get_ui_datamodel_mgr(b) else {
        return false;
    };
    let Some(par_mgr) = (unsafe { rd::<usize>(b + RVA_PAR_MANAGER_PTR) }) else {
        return false;
    };
    if !is_valid_ptr(par_mgr) {
        return false;
    }
    let rw_attr_ptr = b + RVA_PAR_ATTR_BINDING_RW;
    if unsafe { rd::<usize>(rw_attr_ptr) } != Some(b + RVA_PAR_ATTR_BINDING_RW_VTABLE) {
        if !LOGGED_REG_FAIL.swap(true, Ordering::Relaxed) {
            tracing::warn!("intimacy/fappages: rw_attr vtable mismatch — aborting registration");
        }
        return false;
    }
    if REGISTERING
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return REGISTERED.load(Ordering::Acquire);
    }

    let ok = unsafe {
        let Some(dyn_list_par) = init_articles_dynamic_list(b) else {
            REGISTERING.store(false, Ordering::Release);
            return false;
        };

        let Some(tile_ps) =
            register_par_structure(b, HOME_TILE_STATIC.get(), HOME_TILE_BLOB.get() as *mut u8, rw_attr_ptr)
        else {
            REGISTERING.store(false, Ordering::Release);
            return false;
        };
        if let Some(banner_ps) =
            register_par_structure(b, HOME_BANNER_STATIC.get(), HOME_BANNER_BLOB.get() as *mut u8, rw_attr_ptr)
        {
            // Verified `parStructure::AddMember` (`0x14405D470`): `[ps+0x20]` = `parMember**`, `[ps+0x28]` = `u16 count`.
            let members_ptr = rd::<usize>(banner_ps + 0x20).unwrap_or(0);
            let member_count = rd::<u16>(banner_ps + 0x28).unwrap_or(0);
            if is_valid_ptr(members_ptr) && member_count >= 2 {
                let m_label = rd::<usize>(members_ptr).unwrap_or(0);
                let m_show = rd::<usize>(members_ptr + 8).unwrap_or(0);
                if is_valid_ptr(m_label) && is_valid_ptr(m_show) {
                    let banner_data = HOME_BANNER_DATA.get();
                    let label_prop = &mut *BANNER_LABEL_PROP.get();
                    label_prop.vtable = b + RVA_CPAR_DATAMODEL_PROP_VTABLE;
                    label_prop.par_member = m_label;
                    label_prop.data_ptr = core::ptr::addr_of!((*banner_data).focused_app_label) as usize;

                    let show_prop = &mut *BANNER_SHOW_PROP.get();
                    show_prop.vtable = b + RVA_CPAR_DATAMODEL_PROP_VTABLE;
                    show_prop.par_member = m_show;
                    show_prop.data_ptr = core::ptr::addr_of!((*banner_data).show_app_name) as usize;

                    let build_path: unsafe extern "win64" fn(*mut [u32; 2], *const u32, usize) =
                        core::mem::transmute(b + RVA_UI_DATAMODEL_BUILD_PATH);
                    let mut pair_label = [0u32; 2];
                    let path_label = [HASH_UI_HOMESCREEN_APP, HASH_FOCUSED_APP_LABEL];
                    build_path(&mut pair_label, path_label.as_ptr(), path_label.len());
                    let mut pair_show = [0u32; 2];
                    let path_show = [HASH_UI_HOMESCREEN_APP, HASH_SHOW_APP_NAME];
                    build_path(&mut pair_show, path_show.as_ptr(), path_show.len());
                    PAIR_HS_LABEL_SUB.store(pair_label[1], Ordering::Release);
                    PAIR_HS_SHOW_SUB.store(pair_show[1], Ordering::Release);
                    BANNER_PROPS_READY.store(true, Ordering::Release);
                    tracing::info!(
                        "intimacy/fappages: home banner props ready (label_sub={:#010x}, show_sub={:#010x})",
                        pair_label[1],
                        pair_show[1]
                    );
                }
            }
        }
        let Some(ad_ps) =
            register_par_structure(b, AD_ITEM_STATIC.get(), AD_ITEM_BLOB.get() as *mut u8, rw_attr_ptr)
        else {
            REGISTERING.store(false, Ordering::Release);
            return false;
        };

        let nb = NEWS_APP_BLOB.get();
        core::ptr::write_unaligned(
            core::ptr::addr_of_mut!((*nb).m_articles_list.structure_ptr),
            dyn_list_par as u64,
        );
        let Some(news_ps) = register_par_structure(b, NEWS_APP_STATIC.get(), nb as *mut u8, rw_attr_ptr) else {
            REGISTERING.store(false, Ordering::Release);
            return false;
        };

        let rb = ROOT_BLOB.get();
        core::ptr::write_unaligned(core::ptr::addr_of_mut!((*rb).m_home_tile.structure_ptr), tile_ps as u64);
        core::ptr::write_unaligned(core::ptr::addr_of_mut!((*rb).m_news.structure_ptr), news_ps as u64);
        core::ptr::write_unaligned(core::ptr::addr_of_mut!((*rb).m_ad0.structure_ptr), ad_ps as u64);
        core::ptr::write_unaligned(core::ptr::addr_of_mut!((*rb).m_ad1.structure_ptr), ad_ps as u64);
        core::ptr::write_unaligned(core::ptr::addr_of_mut!((*rb).m_ad2.structure_ptr), ad_ps as u64);
        core::ptr::write_unaligned(core::ptr::addr_of_mut!((*rb).m_ad3.structure_ptr), ad_ps as u64);
        core::ptr::write_unaligned(core::ptr::addr_of_mut!((*rb).m_ad4.structure_ptr), ad_ps as u64);
        core::ptr::write_unaligned(core::ptr::addr_of_mut!((*rb).m_ad5.structure_ptr), ad_ps as u64);
        core::ptr::write_unaligned(core::ptr::addr_of_mut!((*rb).m_ad6.structure_ptr), ad_ps as u64);
        core::ptr::write_unaligned(core::ptr::addr_of_mut!((*rb).m_ad7.structure_ptr), ad_ps as u64);
        core::ptr::write_unaligned(core::ptr::addr_of_mut!((*rb).m_ad8.structure_ptr), ad_ps as u64);
        core::ptr::write_unaligned(core::ptr::addr_of_mut!((*rb).m_ad9.structure_ptr), ad_ps as u64);

        let Some(root_ps) = register_par_structure(b, ROOT_STATIC.get(), rb as *mut u8, rw_attr_ptr) else {
            REGISTERING.store(false, Ordering::Release);
            return false;
        };

        bind_and_register_node(
            b,
            ui_mgr,
            HASH_ROOT_FAPPAGES,
            root_ps,
            ROOT_DATA.get() as usize,
            OWN_ROOT_SP.get(),
        )
    };

    if ok {
        REGISTERED.store(true, Ordering::Release);
        tracing::info!("intimacy/fappages: registered FappagesRoot + fwuiDynamicList ({AD_COUNT} Backpage stripper ads)");
    } else {
        tracing::warn!("intimacy/fappages: failed to register FappagesRoot DataModel");
    }
    REGISTERING.store(false, Ordering::Release);
    ok
}

fn notify_datamodel_property(path: &[u32]) {
    let b = base();
    if b == 0 || path.is_empty() {
        return;
    }
    let Some(ui_mgr) = get_ui_datamodel_mgr(b) else {
        return;
    };
    let mut pair = [0u32; 2];
    unsafe {
        let build_path: unsafe extern "win64" fn(*mut [u32; 2], *const u32, usize) =
            core::mem::transmute(b + RVA_UI_DATAMODEL_BUILD_PATH);
        build_path(&mut pair, path.as_ptr(), path.len());
        let notify: unsafe extern "win64" fn(usize, *const [u32; 2]) =
            core::mem::transmute(b + RVA_UI_DATAMODEL_NOTIFY_PROP);
        notify(ui_mgr, &pair);
    }
}

/// Triggers GTA 6's native `UIDataModelMgr` refresh of `UiHomeScreenApp._showAppName` and
/// `UiHomeScreenApp._appHomeScreenFocusedAppLabel` so `GRD_AppName` / `TXT_AppName` immediately
/// re-sync via `hook_ui_datamodel_push_prop` (`0x14100AE30`).
#[inline]
fn refresh_homescreen_banner() {
    notify_datamodel_property(&[HASH_UI_HOMESCREEN_APP, HASH_SHOW_APP_NAME]);
    notify_datamodel_property(&[HASH_UI_HOMESCREEN_APP, HASH_FOCUSED_APP_LABEL]);
}

/// Sets or clears the native home screen `TXT_AppName` / `GRD_AppName` banner override shared by
/// our injected custom phone apps (Fappages & Pester). Passing `Some(label_hash)` displays that
/// localized app name; passing `None` immediately restores Rockstar's real `UiHomeScreenApp` state.
pub fn set_custom_home_banner(label_hash: Option<u32>) {
    match label_hash {
        Some(h) => {
            CUSTOM_BANNER_LABEL.store(h, Ordering::Release);
            unsafe {
                (*HOME_BANNER_DATA.get()).focused_app_label = h;
                (*HOME_BANNER_DATA.get()).show_app_name = 1;
            }
            refresh_homescreen_banner();
        }
        None => {
            if CUSTOM_BANNER_LABEL.swap(0, Ordering::AcqRel) != 0 {
                refresh_homescreen_banner();
            }
        }
    }
}

/// Detour of `UIDataModel::PushPropertyToTarget` (`0x14100AE30`).
/// While a custom home screen tile (Fappages or Pester) is focused (`CUSTOM_BANNER_LABEL != 0`),
/// substitutes our real `CParDataModelProperty` stand-ins (`"Fappages"` / `"Pester"` / `true`) for
/// `UiHomeScreenApp._appHomeScreenFocusedAppLabel` and `UiHomeScreenApp._showAppName` without ever
/// mutating Rockstar's GC script heap or redirecting any vanilla `SCRN_HomeScreen` bindings.
pub unsafe extern "win64" fn hook_ui_datamodel_push_prop(
    group_count: u32,
    groups: usize,
    source_prop: usize,
    source_pair: *const [u32; 2],
    target_p0: u32,
    target_p1: u32,
) {
    let mut effective_prop = source_prop;
    let banner_lbl = CUSTOM_BANNER_LABEL.load(Ordering::Acquire);
    if banner_lbl != 0
        && BANNER_PROPS_READY.load(Ordering::Acquire)
        && is_valid_ptr(source_pair as usize)
    {
        let pair = unsafe { *source_pair };
        if pair[0] == HASH_UI_HOMESCREEN_APP {
            if pair[1] == PAIR_HS_LABEL_SUB.load(Ordering::Acquire) {
                unsafe { (*HOME_BANNER_DATA.get()).focused_app_label = banner_lbl };
                effective_prop = BANNER_LABEL_PROP.get() as usize;
                if LOGGED_BANNER_PUSHES.fetch_add(1, Ordering::Relaxed) < 12 {
                    tracing::info!(
                        "intimacy/fappages: pushed native TXT_AppName -> {banner_lbl:#010x} (target={target_p0:#010x}:{target_p1:#010x})"
                    );
                }
            } else if pair[1] == PAIR_HS_SHOW_SUB.load(Ordering::Acquire) {
                effective_prop = BANNER_SHOW_PROP.get() as usize;
                if LOGGED_BANNER_PUSHES.fetch_add(1, Ordering::Relaxed) < 12 {
                    tracing::info!(
                        "intimacy/fappages: pushed native GRD_AppName.Visible -> true (target={target_p0:#010x}:{target_p1:#010x})"
                    );
                }
            }
        }
    }
    let orig = ORIG_UI_DATAMODEL_PUSH_PROP.load(Ordering::Acquire);
    if orig == 0 {
        return;
    }
    let f: unsafe extern "win64" fn(u32, usize, usize, *const [u32; 2], u32, u32) =
        unsafe { core::mem::transmute(orig) };
    unsafe { f(group_count, groups, effective_prop, source_pair, target_p0, target_p1) };
}

// =================================================================================================
// Native Hooks Called Cleanly From `phone.rs` (Zero Duplicate Detours!)
// =================================================================================================

/// Injects our native Fappages `app_tile` at the end of `UiHomeScreenApp._homeScreenDynamicAppList`.
pub unsafe fn inject_homescreen_tile(b: usize, creator: usize, container: usize) {
    TILE_FOCUSED.store(false, Ordering::Release);
    if !should_expose_fappages() || !ensure_registered_ui_thread() {
        return;
    }
    let count_before = unsafe { rd::<u32>(container + 0x16C).unwrap_or(0) };
    let mut ctx = PathDataContext {
        vtable: b + RVA_UI_PATH_DATA_CONTEXT_VTABLE,
        refcount: 1,
        _pad: 0,
        path: UiDataModelPathBuf::pair(HASH_ROOT_FAPPAGES, HASH_FIELD_HOME_TILE),
    };
    ctx.path.fix_span_ptr();
    let desc = UiItemDesc {
        _unused: [0; 3],
        data_context: (&ctx as *const PathDataContext) as usize,
        template_hash: 0, // DefaultType = phone/app_homescreen/controls/app_tile
        _pad: 0,
        is_selected: 0,
        _pad2: [0; 7],
    };
    let create_item: unsafe extern "win64" fn(usize, usize, *const UiItemDesc, u32) =
        unsafe { core::mem::transmute(b + RVA_UI_ITEM_CREATOR_CREATE_ITEM) };
    unsafe { create_item(creator, container, &desc, count_before) };
    let count_after = unsafe { rd::<u32>(container + 0x16C).unwrap_or(0) };
    tracing::info!("intimacy/fappages: injected native Fappages home screen tile (count {count_before} -> {count_after})");
}

#[inline]
fn is_fappages_news_prop(prop_hash: u32) -> bool {
    matches!(
        prop_hash,
        HASH_ENABLE_INPUTS
            | HASH_BACK_PROMPT_TEXT_LABEL
            | HASH_ITEM_SOURCE_ARTICLES_LIST
            | HASH_DETAILS_HEADER_TEXT
            | HASH_DETAILS_IMAGE_TILED_TEX_ID
            | HASH_DETAILS_IMAGE_TXD
            | HASH_DETAILS_IMAGE_TXN
            | HASH_DETAILS_AUTHOR_TILED_TEX_ID
            | HASH_DETAILS_AUTHOR_TXD
            | HASH_DETAILS_AUTHOR_TXN
            | HASH_DETAILS_AUTHOR_NAME
            | HASH_DETAILS_BODY_TEXT
    )
}

/// Called from `phone.rs::hook_ui_datamodel_path_canonicalize`.
/// While Fappages is open (`VIEW_STATE != Closed`), redirects `UiNewsApp.<prop>` to
/// `[FappagesRoot, _news, <prop>]` so link & unlink stay 100% symmetric and GTA 6's real News app
/// remains completely untouched whenever Fappages is closed.
pub unsafe fn maybe_redirect_news_path(path_ptr: usize) -> bool {
    if !is_open() || !should_expose_fappages() || !is_valid_ptr(path_ptr) {
        return false;
    }
    let Some(span_ptr) = (unsafe { rd::<usize>(path_ptr) }) else {
        return false;
    };
    let Some(span_len) = (unsafe { rd::<usize>(path_ptr + 0x08) }) else {
        return false;
    };
    if span_len != 2 || !is_valid_ptr(span_ptr) {
        return false;
    }
    let Some(h0) = (unsafe { rd::<u32>(span_ptr) }) else {
        return false;
    };
    if h0 != HASH_UI_NEWS_APP {
        return false;
    }
    let Some(h1) = (unsafe { rd::<u32>(span_ptr + 4) }) else {
        return false;
    };
    if !is_fappages_news_prop(h1) || !ensure_registered_ui_thread() {
        return false;
    }

    unsafe {
        let hashes_ptr = (path_ptr + 0x10) as *mut u32;
        core::ptr::write(hashes_ptr.add(0), HASH_ROOT_FAPPAGES);
        core::ptr::write(hashes_ptr.add(1), HASH_FIELD_NEWS);
        core::ptr::write(hashes_ptr.add(2), h1);
        core::ptr::write(path_ptr as *mut usize, hashes_ptr as usize);
        core::ptr::write((path_ptr + 0x08) as *mut usize, 3usize);
        core::ptr::write((path_ptr + 0xD0) as *mut i32, 3i32);
    }

    if LOGGED_REDIRECTS.load(Ordering::Relaxed) < 32 {
        LOGGED_REDIRECTS.fetch_add(1, Ordering::Relaxed);
        tracing::info!("intimacy/fappages: routed UiNewsApp.{h1:#010x} -> FappagesRoot._news.{h1:#010x}");
    }
    true
}

fn load_ad_into_details(idx: usize) {
    let idx = idx.min(AD_COUNT - 1);
    let ad = &active_ads()[idx];
    ACTIVE_AD_IDX.store(idx as i32, Ordering::Release);
    unsafe {
        let root = &mut *ROOT_DATA.get();
        root.news.details_header_text = TXT_AD_HEADLINE_BASE + idx as u32;
        root.news.details_author_name = TXT_AD_SUBTITLE_BASE + idx as u32;
        root.news.details_body_text = TXT_AD_BODY_BASE + idx as u32;
        root.news.details_image_tiled_tex_id = ad.portrait_tex_id;
        root.news.details_author_tiled_tex_id = ad.badge_tex_id;
        root.news.details_image_txd = 0;
        root.news.details_image_txn = 0;
        root.news.details_author_txd = 0;
        root.news.details_author_txn = 0;
    }
    PENDING_DETAILS_NOTIFY.store(true, Ordering::Release);
}

#[inline]
fn ad_index_from_uid(uid: u32) -> Option<usize> {
    if uid >= FAPPAGES_AD_ID_BASE && uid < FAPPAGES_AD_ID_BASE + AD_COUNT as u32 {
        Some((uid - FAPPAGES_AD_ID_BASE) as usize)
    } else {
        None
    }
}

#[inline]
fn is_exit_event_hash(h: u32) -> bool {
    matches!(h, EV_EXIT_CI | EV_EXIT_CS | EV_TEMP_EXIT_CI | EV_TEMP_EXIT_CS)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FeedAction {
    Ignore,
    FocusAd(usize),
    OpenAd(usize),
    ExitFeed,
}

/// Pure classifier for `app_news_main` (`FappagesView::Feed`) events (unit-tested offline).
/// Checks `EXIT` **before** `EV_TYPE_ITEM_SELECTED` because GTA 6's `uiScreenHotkeyBehavior` emits
/// `event_hash == EV_TYPE_ITEM_SELECTED (0xB841_988C)` with `hash_param == EXIT (0x728E_4B44)` on Back!
fn classify_feed_event(event_hash: u32, hash_param: u32, focused_idx: usize) -> FeedAction {
    if event_hash == EV_TYPE_ITEM_FOCUSED {
        if let Some(idx) = ad_index_from_uid(hash_param) {
            return FeedAction::FocusAd(idx);
        }
        return FeedAction::Ignore;
    }
    if is_exit_event_hash(hash_param) || is_exit_event_hash(event_hash) {
        return FeedAction::ExitFeed;
    }
    let is_accept = hash_param == EV_ACCEPT_CI
        || hash_param == EV_ACCEPT_CS
        || event_hash == EV_ACCEPT_CI
        || event_hash == EV_ACCEPT_CS
        || (event_hash == EV_TYPE_ITEM_SELECTED && ad_index_from_uid(hash_param).is_some());
    if is_accept {
        let idx = ad_index_from_uid(hash_param).unwrap_or(focused_idx.min(AD_COUNT - 1));
        return FeedAction::OpenAd(idx);
    }
    FeedAction::Ignore
}

/// Handles `CELLPHONE` channel `UIScriptEvent`s for Fappages home tile + feed + ad detail.
/// Returns `true` if the event was consumed by Fappages (caller should NOT pass it to vanilla).
pub fn handle_cellphone_event(event_hash: u32, hash_param: u32) -> bool {
    if !should_expose_fappages() {
        return false;
    }

    let view = VIEW_STATE.load(Ordering::Acquire);

    // 1. Home screen focus & launch for our Fappages tile (`FAPPAGES_APP_ID = CI_JOAAT("DATING")`)
    if view == FappagesView::Closed as u8 {
        if event_hash == EV_TYPE_ITEM_FOCUSED {
            if hash_param == FAPPAGES_APP_ID {
                crate::pester::clear_tile_focus();
                TILE_FOCUSED.store(true, Ordering::Release);
                set_custom_home_banner(Some(TXT_FAPPAGES_APP_NAME));
                tracing::info!("intimacy/fappages: home screen tile focused (Fappages) -> refreshing native app name banner");
                // Swallow so Rockstar's 10-app home screen script does not blank out `_appHomeScreenFocusedAppLabel`
                // or hide `_showAppName` for our injected custom tiles.
                return true;
            } else if TILE_FOCUSED.swap(false, Ordering::AcqRel) {
                if hash_param != crate::pester::PESTER_APP_ID {
                    set_custom_home_banner(None);
                }
            }
            return false;
        }
        let is_launch = hash_param == EV_LAUNCH_FOCUSED_CI
            || hash_param == EV_LAUNCH_FOCUSED_CS
            || event_hash == EV_LAUNCH_FOCUSED_CI
            || event_hash == EV_LAUNCH_FOCUSED_CS;
        let is_direct_click = event_hash == EV_TYPE_ITEM_SELECTED && hash_param == FAPPAGES_APP_ID;
        if (is_launch && TILE_FOCUSED.load(Ordering::Acquire)) || is_direct_click {
            if ensure_registered_ui_thread() {
                TILE_FOCUSED.store(false, Ordering::Release);
                set_custom_home_banner(None);
                FOCUSED_AD_IDX.store(0, Ordering::Release);
                load_ad_into_details(0);
                apply_stock_news_overrides(true);
                VIEW_STATE.store(FappagesView::Feed as u8, Ordering::Release);
                let ok = request_cellphone_transition(TRANS_TO_APP_NEWS);
                tracing::info!("intimacy/fappages: launched Fappages Backpage feed via to_app_news (ok={ok})");
                return true;
            }
        }
        return false;
    }

    // 2. Inside Fappages Feed (`app_news_main`)
    if view == FappagesView::Feed as u8 {
        let cur_focused = FOCUSED_AD_IDX.load(Ordering::Acquire).clamp(0, (AD_COUNT - 1) as i32) as usize;
        match classify_feed_event(event_hash, hash_param, cur_focused) {
            FeedAction::FocusAd(idx) => {
                FOCUSED_AD_IDX.store(idx as i32, Ordering::Release);
                return true;
            }
            FeedAction::ExitFeed => {
                close_fappages_state();
                let ok = request_cellphone_transition(TRANS_EXIT_APP);
                tracing::info!("intimacy/fappages: exited Fappages feed -> exit_app (ok={ok})");
                return true;
            }
            FeedAction::OpenAd(idx) => {
                let now = crate::now_ms();
                if now.saturating_sub(BACK_RETURNED_AT_MS.load(Ordering::Acquire)) < 250 {
                    return true;
                }
                load_ad_into_details(idx);
                AD_OPENED_AT_MS.store(now, Ordering::Release);
                BOOK_INPUT_ARMED.store(false, Ordering::Release);
                VIEW_STATE.store(FappagesView::AdDetail as u8, Ordering::Release);
                let ok = request_cellphone_transition(TRANS_TO_NEWS_ARTICLE);
                tracing::info!(
                    "intimacy/fappages: opened Backpage ad #{idx} '{}' ({}) -> to_news_article_screen (ok={ok})",
                    active_ads()[idx].display_name,
                    active_ads()[idx].club_name
                );
                return true;
            }
            FeedAction::Ignore => return false,
        }
    }

    // 3. Inside Fappages Ad Detail (`app_news_article`)
    if view == FappagesView::AdDetail as u8 {
        if is_exit_event_hash(hash_param) || is_exit_event_hash(event_hash) {
            BOOK_INPUT_ARMED.store(false, Ordering::Release);
            BACK_RETURNED_AT_MS.store(crate::now_ms(), Ordering::Release);
            VIEW_STATE.store(FappagesView::Feed as u8, Ordering::Release);
            let ok = request_cellphone_transition(TRANS_ARTICLE_BACK);
            tracing::info!("intimacy/fappages: returned from ad detail -> back (0x3741_8674, ok={ok})");
            return true;
        }
        return false;
    }

    false
}

/// Called from `lib.rs::tick_frame` when the player activates the native `"Text <Name> to Book"` `CUiPrompt`
/// on `app_news_article`. Closes Fappages cleanly and opens the chosen stripper's native WhatUp! booking chat!
pub fn on_book_prompt_triggered() {
    if VIEW_STATE.load(Ordering::Acquire) != FappagesView::AdDetail as u8 {
        return;
    }
    let idx = ACTIVE_AD_IDX.load(Ordering::Acquire).clamp(0, (AD_COUNT - 1) as i32) as usize;
    close_fappages_state();
    crate::phone::open_escort_booking_chat(idx);
    tracing::info!(
        "intimacy/fappages: 'Text to Book' triggered for ad #{idx} '{}' -> opening native WhatUp! booking chat",
        active_ads()[idx].display_name
    );
}

/// Per-frame main-thread tick (called right after `phone::tick()`).
pub fn tick() {
    if !is_enabled() {
        UNLOCKED_CACHED.store(false, Ordering::Release);
        close_fappages_state();
        return;
    }

    let player_ped = local_player_ped().filter(|&p| is_ped_live(p));
    let protag = player_ped.and_then(|_| active_protagonist());
    let unlocked = protag.is_some() && !is_on_mission();
    if let Some(p) = protag {
        let want_lucia = p == ActiveProtagonist::Lucia;
        if want_lucia != LUCIA_MODE.load(Ordering::Acquire) {
            close_fappages_state();
            sync_roster_for_protagonist(want_lucia);
            tracing::info!(
                "intimacy/fappages: switched active roster -> {}",
                if want_lucia { "Lucia (Men's Edition)" } else { "Jason (Escorts)" }
            );
        }
    }
    let prev = UNLOCKED_CACHED.swap(unlocked, Ordering::AcqRel);
    if unlocked != prev {
        tracing::info!("intimacy/fappages: gate state -> unlocked={unlocked}");
    }
    if !unlocked {
        TILE_FOCUSED.store(false, Ordering::Release);
        close_fappages_state();
        return;
    }

    // If the player pocketed the phone, clear stale home tile focus & restore vanilla News labels.
    if !is_cellphone_active() {
        if TILE_FOCUSED.swap(false, Ordering::AcqRel) {
            set_custom_home_banner(None);
        }
        if is_open() {
            close_fappages_state();
        }
    }

    // Flush deferred detail-view DataModel notifications safely from main thread (`tid != ui_owner_tid`).
    if PENDING_DETAILS_NOTIFY.swap(false, Ordering::AcqRel) && is_open() {
        notify_datamodel_property(&[HASH_ROOT_FAPPAGES, HASH_FIELD_NEWS, HASH_DETAILS_HEADER_TEXT]);
        notify_datamodel_property(&[HASH_ROOT_FAPPAGES, HASH_FIELD_NEWS, HASH_DETAILS_AUTHOR_NAME]);
        notify_datamodel_property(&[HASH_ROOT_FAPPAGES, HASH_FIELD_NEWS, HASH_DETAILS_BODY_TEXT]);
        notify_datamodel_property(&[HASH_ROOT_FAPPAGES, HASH_FIELD_NEWS, HASH_DETAILS_IMAGE_TILED_TEX_ID]);
        notify_datamodel_property(&[HASH_ROOT_FAPPAGES, HASH_FIELD_NEWS, HASH_DETAILS_AUTHOR_TILED_TEX_ID]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn joaat_cs(s: &str) -> u32 {
        let mut h = 0u32;
        for &b in s.as_bytes() {
            h = h.wrapping_add(b as u32);
            h = h.wrapping_add(h << 10);
            h ^= h >> 6;
        }
        h = h.wrapping_add(h << 3);
        h ^= h >> 11;
        h = h.wrapping_add(h << 15);
        h
    }

    fn joaat_ci(s: &str) -> u32 {
        joaat_cs(&s.to_ascii_lowercase())
    }

    #[test]
    fn datamodel_and_transition_hashes_match_verified_game_strings() {
        assert_eq!(HASH_UI_HOMESCREEN_APP, joaat_cs("UiHomeScreenApp"));
        assert_eq!(HASH_HOMESCREEN_DYNAMIC_APP_LIST, joaat_cs("_homeScreenDynamicAppList"));
        assert_eq!(HASH_FOCUSED_APP_LABEL, joaat_cs("_appHomeScreenFocusedAppLabel"));
        assert_eq!(HASH_SHOW_APP_NAME, joaat_cs("_showAppName"));
        assert_eq!(HASH_STRUCT_HOME_BANNER, joaat_cs("FappagesHomeBanner"));
        assert_eq!(HASH_UI_NEWS_APP, joaat_cs("UiNewsApp"));
        assert_eq!(HASH_ITEM_SOURCE_ARTICLES_LIST, joaat_cs("_itemSourceArticlesList"));
        assert_eq!(HASH_DETAILS_HEADER_TEXT, joaat_cs("_detailsViewHeaderText"));
        assert_eq!(HASH_DETAILS_IMAGE_TILED_TEX_ID, joaat_cs("_detailsViewImageTiledTextureId"));
        assert_eq!(HASH_DETAILS_AUTHOR_NAME, joaat_cs("_detailsViewAuthorName"));
        assert_eq!(HASH_DETAILS_BODY_TEXT, joaat_cs("_detailsViewBodyText"));
        assert_eq!(HASH_ROOT_FAPPAGES, joaat_cs("FappagesRoot"));
        assert_eq!(HASH_FIELD_HOME_TILE, joaat_cs("_homeTile"));
        assert_eq!(HASH_FIELD_NEWS, joaat_cs("_news"));
        assert_eq!(HASH_TPL_BREAKING_NEWS_CI, joaat_ci("BreakingNews"));
        assert_eq!(HASH_TPL_STANDARD_CI, joaat_ci("Standard"));
        assert_eq!(STOCK_LABEL_BREAKING_NEWS, joaat_ci("BREAKING_NEWS"));
        assert_eq!(STOCK_LABEL_CAF_GOBACK, joaat_ci("CAF_GOBACK"));
        assert_eq!(TRANS_TO_APP_NEWS, joaat_ci("to_app_news"));
        assert_eq!(TRANS_TO_NEWS_ARTICLE, joaat_ci("to_news_article_screen"));
        assert_eq!(TRANS_ARTICLE_BACK, joaat_ci("back"));
        assert_eq!(TRANS_EXIT_APP, joaat_ci("exit_app"));
        for i in 0..AD_COUNT {
            assert_eq!(HASH_FIELD_ADS[i], joaat_cs(&format!("_ad{i}")));
        }
    }

    #[test]
    fn all_ten_ads_have_nonzero_models_portraits_and_skin_tone_genitals() {
        assert_eq!(FAPPAGES_ADS.len(), AD_COUNT);
        for (i, ad) in FAPPAGES_ADS.iter().enumerate() {
            assert_ne!(ad.model_key, 0, "ad {i} missing model_key");
            assert_ne!(ad.portrait_tex_id, 0, "ad {i} missing portrait");
            assert_ne!(ad.nude_profile.nipples, 0, "ad {i} missing nipples");
            assert_ne!(ad.nude_profile.genitals, 0, "ad {i} missing genitals");
            assert!(!ad.nude_profile.is_mandy, "ad {i} should not be flagged is_mandy");
            let spec = ad.to_companion_spec(i);
            assert!(!spec.requires_pipework);
            assert!(!spec.is_mandy_bootycall);
        }
        assert_eq!(FAPPAGES_MALE_ADS.len(), AD_COUNT);
        for (i, ad) in FAPPAGES_MALE_ADS.iter().enumerate() {
            assert_ne!(ad.model_key, 0, "male ad {i} missing model_key");
            assert_ne!(ad.portrait_tex_id, 0, "male ad {i} missing portrait");
            assert!(ad.rate_usd >= 150, "male ad {i} missing rate_usd");
            let prof = FAPPAGES_MALE_NUDE_PROFILES[i];
            assert!(!prof.is_jason && prof.genitals != 0, "male ad {i} missing male genital profile");
        }
    }

    #[test]
    fn ad_uid_roundtrips_cleanly() {
        for i in 0..AD_COUNT {
            assert_eq!(ad_index_from_uid(FAPPAGES_AD_ID_BASE + i as u32), Some(i));
        }
        assert_eq!(ad_index_from_uid(FAPPAGES_AD_ID_BASE + AD_COUNT as u32), None);
        assert_eq!(ad_index_from_uid(0), None);
    }

    #[test]
    fn feed_exit_never_reopens_focused_ad_when_hotkey_sends_item_selected() {
        assert_eq!(FAPPAGES_APP_ID, joaat_ci("DATING"));
        // GTA 6's Back hotkey sends `EV_TYPE_ITEM_SELECTED` with `hash_param == EXIT`: MUST exit, NEVER open!
        assert_eq!(classify_feed_event(EV_TYPE_ITEM_SELECTED, EV_EXIT_CI, 8), FeedAction::ExitFeed);
        assert_eq!(classify_feed_event(EV_TYPE_ITEM_SELECTED, EV_EXIT_CS, 8), FeedAction::ExitFeed);
        assert_eq!(classify_feed_event(0x4A86_5EDE, EV_EXIT_CI, 3), FeedAction::ExitFeed);
        // Selecting an ad via ACCEPT or direct item select opens that ad cleanly
        assert_eq!(classify_feed_event(0x4A86_5EDE, EV_ACCEPT_CI, 2), FeedAction::OpenAd(2));
        assert_eq!(
            classify_feed_event(EV_TYPE_ITEM_SELECTED, FAPPAGES_AD_ID_BASE + 5, 2),
            FeedAction::OpenAd(5)
        );
        // Focusing an ad updates focused index
        assert_eq!(
            classify_feed_event(EV_TYPE_ITEM_FOCUSED, FAPPAGES_AD_ID_BASE + 7, 0),
            FeedAction::FocusAd(7)
        );
    }
}
