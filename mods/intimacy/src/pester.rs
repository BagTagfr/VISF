//! **Pester** — 100% Native GTA 6 Canon Dating App (`app_dating` / `UiDatingApp`) for VISF.
//!
//! Coexists cleanly alongside **Fappages** (`app_news`) and **Mandy Bootycall** (`WhatUp!`):
//! - Injects a native `"Pester"` app tile onto Jason's smartphone home screen
//!   (`UiHomeScreenApp._homeScreenDynamicAppList` -> `app_tile`, `_cellphoneAppId = CI_JOAAT("PESTER")`,
//!   custom Tinder-style flame icon `0x59F8_0CD8_5776_D231` packed into unused `APP_ICON_CRYPTO`
//!   slot in `ttdb_ui.ttpf`).
//! - Uses GTA 6's actual canon `app_dating` (`to_app_dating = 0xC1B3_C5BE`) flow:
//!   - `SCRN_App_Dating_Main` (`UiDatingApp`): full-screen vertical swipe card with custom AI-generated
//!     Vice City `512×1024` profile photo (`_profileTiledTextureId`), name/age (`_profileNameText`),
//!     gym/beach occupation (`_occupationText`), bio (`_bioText`), and native **Like** (`LIKE`) /
//!     **Dislike** (`DISLIKE`) / **Back** (`EXIT`) hotkeys across KB+M & Controller.
//!   - Pressing **Dislike** cycles smoothly through all 20 curated Vice City Gym & Beach women.
//!   - Pressing **Like** transitions via `to_dating_app_match` (`0x2540_5B31`) into GTA 6's native
//!     **"IT'S A MATCH!"** screen (`SCRN_App_Dating_Match`) displaying Jason's avatar (`CONTACT_JASON`)
//!     alongside her matched profile photo, with a native **`CUiPrompt`** (`"Message <Name> on WhatUp!"`)
//!     that hops straight into VISF's live-verified **WhatUp!** chatroom (`rate_usd = 0`, free meetup!)
//!     and dispatches her real in-game 3D ped (`model_key` + `outfit_id`) at her real GTA 6 Vice City gym
//!     or Ocean Beach pickup spot (or straight up to Jason's crib if nearby), complete with exact
//!     skin-tone-matched nipples, areolas, and whitelisted `FEM_GENITALS`!

use std::cell::UnsafeCell;
use std::ffi::CStr;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU8, AtomicU32, AtomicU64, Ordering};

use crate::bootycall::CompanionSpec;
use crate::math::Vec3;
use crate::rva::{
    ActiveProtagonist, RVA_CREATE_PAR_DATAMODEL_NODE, RVA_PAR_ATTR_BINDING_RW, RVA_PAR_ATTR_BINDING_RW_VTABLE,
    RVA_PAR_DATAMODEL_BIND, RVA_PAR_MANAGER_PTR, RVA_PAR_REGISTER_STATIC, RVA_UI_DATAMODEL_BUILD_PATH,
    RVA_UI_DATAMODEL_MGR_PTR, RVA_UI_DATAMODEL_NOTIFY_PROP, RVA_UI_DATAMODEL_REGISTER_ROOT,
    RVA_UI_ITEM_CREATOR_CREATE_ITEM, RVA_UI_PATH_DATA_CONTEXT_VTABLE, active_protagonist, base, is_cellphone_active,
    is_on_mission, is_ped_live, is_valid_ptr, local_player_ped, rd, request_cellphone_transition,
};
use crate::undress::{
    FemaleNudeProfile, ITEM_GENITALS_DEEP_BROWN, ITEM_GENITALS_FAIR_ASIAN, ITEM_GENITALS_LIGHT_CAU,
    ITEM_GENITALS_OLIVE_LATINA, ITEM_GENITALS_VICKI_TAN, MaleNudeProfile,
};

// =================================================================================================
// Verified GTA 6 Vice City Gym & Ocean Beach Coordinates (`common.rpf/7a4b597030b89851.xml`)
// =================================================================================================

/// Ajax Gym (North Vice Beach) — `LOCATION_AJAX_NAME` (`NB24_GYM_2_GFA_BESPOKE`).
pub const GYM_AJAX_POS: Vec3 = Vec3::new(1407.91, 1776.23, 7.40);
/// Venus Fitness (South Beach / Ocean Beach) — `LOCATION_VENUSFITNESS_NAME` (`SB21_GYM_1_GFA`).
pub const GYM_VENUS_POS: Vec3 = Vec3::new(1599.93, 365.84, 4.30);
/// Zenith Gym (Downtown South) — `LOCATION_ZENITH_NAME` (`DN32C_GYM_1_GFA`).
pub const GYM_ZENITH_POS: Vec3 = Vec3::new(-817.72, -566.52, 4.92);
/// Dynamix Fitness (Crosstown North) — `LOCATION_DYNAMIX_FITNESS_NAME` (`NM09_GYM_1_GFA`).
pub const GYM_DYNAMIX_POS: Vec3 = Vec3::new(-367.27, 1510.53, 5.42);
/// Ocean Beach Sixth & Harper Promenade — `LOCATION_OCEAN_BEACH_SIXTH_HARPER_NAME`.
pub const SPOT_OCEAN_BEACH_POS: Vec3 = Vec3::new(1564.53, 216.90, 3.10);

// =================================================================================================
// Verified Native TiledTextureId Hashes (`ttdb_ui.ttpf`, MurmurHash3_x64 seed=0)
// =================================================================================================

/// Custom 128×128 Pester Tinder-style coral/pink flame icon packed into unused `APP_ICON_CRYPTO`
/// slot (`0x59F8_0CD8_5776_D231`) in `ttdb_ui.ttpf`.
const TEX_APP_ICON_DATING: u64 = 0x59F8_0CD8_5776_D231;
/// Jason's contact avatar (`CONTACT_JASON`, 128×128) for Match screen rear avatar.
const TEX_CONTACT_JASON: u64 = 0x5D6B_EE33_AE68_1F21;
/// Lucia's contact avatar (`CONTACT_LUCIA`, 128×128, chunk 2559 in stock `ttdb_ui.ttpf`) for Match screen rear avatar.
const TEX_CONTACT_LUCIA: u64 = 0x36EE_9397_EF89_C669;

// 20 dedicated 512×1024 BC1_64K slots patched with our AI-generated Vice City Pester portraits
// (`GRID_SML_P_CARD_ANTH_S1_C01_BACK` .. `GRID_SML_P_CARD_BASEB_T1_C08_V01_BACK`).
const PHOTO_VALERIA: u64 = 0xD89C_EA28_CDE7_8996;
const PHOTO_IMANI: u64 = 0xE420_B45D_ECA6_6029;
const PHOTO_KIRA: u64 = 0x5808_51F8_DC99_DBC6;
const PHOTO_CHLOE: u64 = 0x7B4B_5D72_D4B7_AABB;
const PHOTO_BRIANNA: u64 = 0x6C67_3BEB_519B_2C94;
const PHOTO_CAMILA: u64 = 0x5529_89EC_0CD7_B4E1;
const PHOTO_BAILEY: u64 = 0x8EDB_D76D_D2D8_E9B1;
const PHOTO_KAT: u64 = 0x7C89_B210_A118_526F;
const PHOTO_ANDY: u64 = 0x344C_26D6_0C4D_D8C4;
const PHOTO_PRIYA: u64 = 0x6154_01C9_5FF4_1D95;
const PHOTO_MEI: u64 = 0xB069_D4A0_4439_FDCC;
const PHOTO_ELENA: u64 = 0xA948_5BBC_AA19_490C;
const PHOTO_NIA: u64 = 0xB34B_5315_DA67_8F4F;
const PHOTO_SOFIA: u64 = 0xCA24_6EE9_29D8_9486;
const PHOTO_GABRIELA: u64 = 0x1561_9556_266A_4D66;
const PHOTO_SKYLAR: u64 = 0x2E04_10DC_39D4_3C86;
const PHOTO_TASHA: u64 = 0x53DB_CCF2_E741_743B;
const PHOTO_ZOE: u64 = 0x39EF_4D2F_DFF9_80E8;
const PHOTO_MONIQUE: u64 = 0x18CA_296F_941C_DE1A;
const PHOTO_AANYA: u64 = 0x2BAA_4EE4_A7F5_D3AA;

// Verified `BODYNIPPLES` / `AREOLAS` / `STAGE_SKIN` item hashes from `packs.rpf`:
const NIP_LIGHT_CAU: u32 = 0x768F_20FB;
const NIP_VICKI: u32 = 0xC4F3_ABEA;
const NIP_DEEP_BROWN: u32 = 0x42D6_759A;
const NIP_OLIVE_LATINA: u32 = 0xC132_81A0;
const NIP_FAIR_ASIAN: u32 = 0x1E03_60B1;

const AREO_LIGHT: u32 = 0x5B0D_65BE;
const AREO_TAN: u32 = 0xB6EB_5CA8;
const AREO_DEEP_A: u32 = 0xB3AC_D627;
const AREO_DEEP_B: u32 = 0xB333_9615;
const AREO_WARM: u32 = 0x7998_A2D4;

// =================================================================================================
// Curated 20-Woman Vice City Gym & Ocean Beach Pester Roster (All 5 Ethnicities, Zero Duplicates)
// =================================================================================================

pub const PROFILE_COUNT: usize = 20;

#[derive(Clone, Copy)]
pub struct PesterProfile {
    pub display_name: &'static str,
    pub display_name_cstr: &'static CStr,
    pub card_name_cstr: &'static CStr,
    pub occupation_cstr: &'static CStr,
    pub bio_cstr: &'static CStr,
    pub matched_cstr: &'static CStr,
    pub model_key: u64,
    pub outfit_id: Option<u32>,
    pub portrait_tex_id: u64,
    pub pickup_pos: Vec3,
    pub pickup_area_name: &'static str,
    pub nude_profile: FemaleNudeProfile,
    pub chat_opening_cstr: &'static CStr,
    pub chat_resp_cstr: &'static CStr,
    pub chat_reply_crib_cstr: &'static CStr,
    pub chat_reply_spot_cstr: &'static CStr,
}

impl PesterProfile {
    pub const fn name_label_hash(&self, idx: usize) -> u32 {
        TXT_PESTER_NAME_BASE + idx as u32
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
            rate_usd: 0, // Free Pester dating match!
            nude_profile: self.nude_profile,
            male_nude_profile: None,
        }
    }
}

pub const PESTER_PROFILES: [PesterProfile; PROFILE_COUNT] = [
    // [0] Valeria — Latina, Ajax Gym (blue sports bra + turquoise leggings + visor)
    PesterProfile {
        display_name: "Valeria",
        display_name_cstr: c"Valeria",
        card_name_cstr: c"Valeria, 24",
        occupation_cstr: c"Fitness Coach  |  Ajax Gym (Vice Beach)",
        bio_cstr: c"Never skip leg day. Looking for a strong Vice City guy who can spot my squats and keep up with my cardio after dark.",
        matched_cstr: c"You and Valeria matched on Pester! Press A / Enter to message her on WhatUp!",
        model_key: 0x34AC_974D_6DDD_663E,
        outfit_id: Some(0x4727_7F21),
        portrait_tex_id: PHOTO_VALERIA,
        pickup_pos: GYM_AJAX_POS,
        pickup_area_name: "Ajax Gym in Vice Beach",
        nude_profile: FemaleNudeProfile::stripper(NIP_OLIVE_LATINA, AREO_WARM, 0, ITEM_GENITALS_OLIVE_LATINA),
        chat_opening_cstr: c"Hey handsome ;) Saw we matched on Pester! Just finished legs at Ajax Gym — wanna come scoop me or should I head to your place?",
        chat_resp_cstr: c"Meet up with Valeria!",
        chat_reply_crib_cstr: c"Say less papi ;) Heading straight over to your crib right now!",
        chat_reply_spot_cstr: c"Bet ;) I'm right outside Ajax Gym on Vice Beach — come pick me up!",
    },
    // [1] Imani — Black, Venus Fitness (grey halter sports bra + glossy black leggings + glasses)
    PesterProfile {
        display_name: "Imani",
        display_name_cstr: c"Imani",
        card_name_cstr: c"Imani, 25",
        occupation_cstr: c"Pilates & Glute Coach  |  Venus Fitness",
        bio_cstr: c"Glasses stay on, stress stays off. Swipe right if you know how to drive fast and treat a curvy baddie right.",
        matched_cstr: c"You and Imani matched on Pester! Press A / Enter to message her on WhatUp!",
        model_key: 0xD02D_DECB_51E0_265D,
        outfit_id: Some(0x3E27_7AEC),
        portrait_tex_id: PHOTO_IMANI,
        pickup_pos: GYM_VENUS_POS,
        pickup_area_name: "Venus Fitness in Ocean Beach",
        nude_profile: FemaleNudeProfile::stripper(NIP_DEEP_BROWN, AREO_DEEP_A, 0, ITEM_GENITALS_DEEP_BROWN),
        chat_opening_cstr: c"Heyyy ;) Imani from Pester! Wrapping up at Venus Fitness — you trying to link up tonight?",
        chat_resp_cstr: c"Meet up with Imani!",
        chat_reply_crib_cstr: c"Ooh say no more. Pulling up to your place in a sec ;)",
        chat_reply_spot_cstr: c"Come grab me outside Venus Fitness in Ocean Beach — I'm ready!",
    },
    // [2] Kira — Asian, Zenith Gym (pink/purple tie-dye set + glasses)
    PesterProfile {
        display_name: "Kira",
        display_name_cstr: c"Kira",
        card_name_cstr: c"Kira, 23",
        occupation_cstr: c"Personal Trainer  |  Zenith Gym",
        bio_cstr: c"Tie-dye sets, iced matcha, and zero small talk. Let's skip the awkward coffee date and go straight to the fun part.",
        matched_cstr: c"You and Kira matched on Pester! Press A / Enter to message her on WhatUp!",
        model_key: 0x7145_8D0B_04B4_3BE6,
        outfit_id: Some(0x8EAA_AB96),
        portrait_tex_id: PHOTO_KIRA,
        pickup_pos: GYM_ZENITH_POS,
        pickup_area_name: "Zenith Gym in Downtown Vice City",
        nude_profile: FemaleNudeProfile::stripper(NIP_FAIR_ASIAN, AREO_WARM, 0, ITEM_GENITALS_FAIR_ASIAN),
        chat_opening_cstr: c"Hi cutie ;) Kira from Pester! Just got off the floor at Zenith Gym — free right now?",
        chat_resp_cstr: c"Meet up with Kira!",
        chat_reply_crib_cstr: c"Yay! Heading right over to your place now ;)",
        chat_reply_spot_cstr: c"Pull up outside Zenith Gym Downtown — I'll hop right in!",
    },
    // [3] Chloe — Caucasian, Ocean Beach (hot-pink cross-strap bikini)
    PesterProfile {
        display_name: "Chloe",
        display_name_cstr: c"Chloe",
        card_name_cstr: c"Chloe, 22",
        occupation_cstr: c"Swimwear Model  |  Ocean Beach",
        bio_cstr: c"Sun, saltwater, and terrible decisions in Vice City. Swipe right if you've got AC at your place and strong hands.",
        matched_cstr: c"You and Chloe matched on Pester! Press A / Enter to message her on WhatUp!",
        model_key: 0xAC4B_AF73_C30F_4990,
        outfit_id: Some(0x2656_DF1A),
        portrait_tex_id: PHOTO_CHLOE,
        pickup_pos: SPOT_OCEAN_BEACH_POS,
        pickup_area_name: "Ocean Beach Boardwalk",
        nude_profile: FemaleNudeProfile::stripper(NIP_VICKI, AREO_TAN, 0, ITEM_GENITALS_VICKI_TAN),
        chat_opening_cstr: c"Hey handsome ;) Chloe from Pester! Still down at Ocean Beach in my bikini — wanna hang out?",
        chat_resp_cstr: c"Meet up with Chloe!",
        chat_reply_crib_cstr: c"Mmm yes please! On my way over to your crib right now ;)",
        chat_reply_spot_cstr: c"Come scoop me by Sixth & Harper on Ocean Beach — see you in a min!",
    },
    // [4] Brianna — Black, Ocean Beach (cream bikini + gold body chain)
    PesterProfile {
        display_name: "Brianna",
        display_name_cstr: c"Brianna",
        card_name_cstr: c"Brianna, 25",
        occupation_cstr: c"Poolside Promoter  |  Vice Beach",
        bio_cstr: c"Gold body chains and sunset vibes. Thick in all the right places and definitely not looking for a pen pal.",
        matched_cstr: c"You and Brianna matched on Pester! Press A / Enter to message her on WhatUp!",
        model_key: 0x21B7_0666_A251_1C22,
        outfit_id: Some(0x327B_71AD),
        portrait_tex_id: PHOTO_BRIANNA,
        pickup_pos: SPOT_OCEAN_BEACH_POS,
        pickup_area_name: "Ocean Beach in Vice Beach",
        nude_profile: FemaleNudeProfile::stripper(NIP_DEEP_BROWN, AREO_DEEP_B, 0, ITEM_GENITALS_DEEP_BROWN),
        chat_opening_cstr: c"What's good handsome ;) Brianna from Pester. Just left the pool party — wanna link up?",
        chat_resp_cstr: c"Meet up with Brianna!",
        chat_reply_crib_cstr: c"On my way to your place right now baby. Leave the door open ;)",
        chat_reply_spot_cstr: c"Meet me by Ocean Beach Sixth & Harper — I'm right out front!",
    },
    // [5] Camila — Latina, Ocean Beach (ivory cutout bikini + floral thigh tattoo)
    PesterProfile {
        display_name: "Camila",
        display_name_cstr: c"Camila",
        card_name_cstr: c"Camila, 26",
        occupation_cstr: c"Yacht Hostess  |  Vice Marina",
        bio_cstr: c"Off the boat early and looking for trouble. Curves, ink, and zero filter — message me if you can handle it.",
        matched_cstr: c"You and Camila matched on Pester! Press A / Enter to message her on WhatUp!",
        model_key: 0x21B7_0666_A251_1C22,
        outfit_id: Some(0xCA18_20E8),
        portrait_tex_id: PHOTO_CAMILA,
        pickup_pos: SPOT_OCEAN_BEACH_POS,
        pickup_area_name: "Ocean Beach Promenade",
        nude_profile: FemaleNudeProfile::stripper(NIP_OLIVE_LATINA, AREO_WARM, 0, ITEM_GENITALS_OLIVE_LATINA),
        chat_opening_cstr: c"Hola guapo ;) Camila from Pester! Ready to show me a good time tonight?",
        chat_resp_cstr: c"Meet up with Camila!",
        chat_reply_crib_cstr: c"Si papi ;) Heading straight to your place right now!",
        chat_reply_spot_cstr: c"Come pick me up by Ocean Beach — waiting for you!",
    },
    // [6] Bailey — Caucasian, Venus Fitness (`cs_bailey`, white halter + teal marble leggings)
    PesterProfile {
        display_name: "Bailey",
        display_name_cstr: c"Bailey",
        card_name_cstr: c"Bailey, 24",
        occupation_cstr: c"Yoga & Wellness  |  Venus Fitness",
        bio_cstr: c"Good energy, flexible body, and bad intentions. Always down for a post-workout hangout at your place.",
        matched_cstr: c"You and Bailey matched on Pester! Press A / Enter to message her on WhatUp!",
        model_key: 0x34E7_08A2_3009_DDB6,
        outfit_id: Some(0x3D54_1106),
        portrait_tex_id: PHOTO_BAILEY,
        pickup_pos: GYM_VENUS_POS,
        pickup_area_name: "Venus Fitness in Ocean Beach",
        nude_profile: FemaleNudeProfile::stripper(NIP_LIGHT_CAU, AREO_LIGHT, 0, ITEM_GENITALS_LIGHT_CAU),
        chat_opening_cstr: c"Hey! Bailey from Pester ;) Just got out of yoga at Venus Fitness — wanna hang out?",
        chat_resp_cstr: c"Meet up with Bailey!",
        chat_reply_crib_cstr: c"Awesome, heading straight over to your crib now ;)",
        chat_reply_spot_cstr: c"Come grab me outside Venus Fitness — I'm stretching out front!",
    },
    // [7] Kat — Caucasian, Zenith Gym (`cs_kat`, retro white glasses + hot-pink leggings)
    PesterProfile {
        display_name: "Kat",
        display_name_cstr: c"Kat",
        card_name_cstr: c"Kat, 25",
        occupation_cstr: c"Spin Instructor  |  Zenith Gym",
        bio_cstr: c"High cadence, loud playlists, and zero patience for boring guys. Swipe right if you like a girl with attitude.",
        matched_cstr: c"You and Kat matched on Pester! Press A / Enter to message her on WhatUp!",
        model_key: 0xC109_B0FC_FA93_4AE2,
        outfit_id: Some(0x93AA_80BD),
        portrait_tex_id: PHOTO_KAT,
        pickup_pos: GYM_ZENITH_POS,
        pickup_area_name: "Zenith Gym in Downtown Vice City",
        nude_profile: FemaleNudeProfile::stripper(NIP_VICKI, AREO_TAN, 0, ITEM_GENITALS_VICKI_TAN),
        chat_opening_cstr: c"Hey trouble ;) Kat from Pester! Done teaching spin at Zenith — you free?",
        chat_resp_cstr: c"Meet up with Kat!",
        chat_reply_crib_cstr: c"Hell yeah, pulling up to your place right now ;)",
        chat_reply_spot_cstr: c"Scoop me outside Zenith Gym Downtown — don't keep me waiting!",
    },
    // [8] Andy — Asian, Dynamix Fitness (`cs_andy`, tattooed bob + white halter + sage leggings)
    PesterProfile {
        display_name: "Andy",
        display_name_cstr: c"Andy",
        card_name_cstr: c"Andy, 23",
        occupation_cstr: c"Cross-Training  |  Dynamix Fitness",
        bio_cstr: c"Tattoos, heavy lifts, and late-night drives through Vice City. Come see if you can out-lift me.",
        matched_cstr: c"You and Andy matched on Pester! Press A / Enter to message her on WhatUp!",
        model_key: 0xF2E1_4BD4_FCEB_B54F,
        outfit_id: Some(0x052B_863A),
        portrait_tex_id: PHOTO_ANDY,
        pickup_pos: GYM_DYNAMIX_POS,
        pickup_area_name: "Dynamix Fitness in Crosstown",
        nude_profile: FemaleNudeProfile::stripper(NIP_FAIR_ASIAN, AREO_WARM, 0, ITEM_GENITALS_FAIR_ASIAN),
        chat_opening_cstr: c"Yo ;) Andy from Pester! Just wrapped my session at Dynamix — down to chill?",
        chat_resp_cstr: c"Meet up with Andy!",
        chat_reply_crib_cstr: c"Cool, heading straight over to your crib now!",
        chat_reply_spot_cstr: c"I'm outside Dynamix Fitness in Crosstown — pull up!",
    },
    // [9] Priya — South Asian, Dynamix Fitness (thick curves + plunging black halter + leopard leggings)
    PesterProfile {
        display_name: "Priya",
        display_name_cstr: c"Priya",
        card_name_cstr: c"Priya, 27",
        occupation_cstr: c"Dance Cardio  |  Dynamix Fitness",
        bio_cstr: c"Leopard print, full curves, and Vice City nightlife energy. Looking for a real man who appreciates thickness.",
        matched_cstr: c"You and Priya matched on Pester! Press A / Enter to message her on WhatUp!",
        model_key: 0x2916_A0D4_8994_052D,
        outfit_id: Some(0x5B3B_9255),
        portrait_tex_id: PHOTO_PRIYA,
        pickup_pos: GYM_DYNAMIX_POS,
        pickup_area_name: "Dynamix Fitness in Crosstown",
        nude_profile: FemaleNudeProfile::stripper(NIP_OLIVE_LATINA, AREO_WARM, 0, ITEM_GENITALS_OLIVE_LATINA),
        chat_opening_cstr: c"Hey handsome ;) Priya from Pester! Ready for a wild night in Vice City?",
        chat_resp_cstr: c"Meet up with Priya!",
        chat_reply_crib_cstr: c"Mmm I'm on my way to your place right now babe ;)",
        chat_reply_spot_cstr: c"Come pick me up outside Dynamix Fitness in Crosstown!",
    },
    // [10] Mei — Asian, Zenith Gym (burgundy visor + AirPods + grey bra + black leggings)
    PesterProfile {
        display_name: "Mei",
        display_name_cstr: c"Mei",
        card_name_cstr: c"Mei, 24",
        occupation_cstr: c"Strength Coach  |  Zenith Gym",
        bio_cstr: c"Quiet in the gym, definitely not quiet behind closed doors. Swipe right if you don't waste time.",
        matched_cstr: c"You and Mei matched on Pester! Press A / Enter to message her on WhatUp!",
        model_key: 0x5398_651F_C7A6_673A,
        outfit_id: Some(0xAEBB_37D0),
        portrait_tex_id: PHOTO_MEI,
        pickup_pos: GYM_ZENITH_POS,
        pickup_area_name: "Zenith Gym in Downtown Vice City",
        nude_profile: FemaleNudeProfile::stripper(NIP_FAIR_ASIAN, AREO_WARM, 0, ITEM_GENITALS_FAIR_ASIAN),
        chat_opening_cstr: c"Hey ;) Mei from Pester! Just finished training at Zenith Gym — wanna meet up?",
        chat_resp_cstr: c"Meet up with Mei!",
        chat_reply_crib_cstr: c"Heading straight over to your crib now ;)",
        chat_reply_spot_cstr: c"Come grab me outside Zenith Gym Downtown!",
    },
    // [11] Elena — Latina, Ajax Gym (turquoise matching gym set + gold chain + neon nails)
    PesterProfile {
        display_name: "Elena",
        display_name_cstr: c"Elena",
        card_name_cstr: c"Elena, 24",
        occupation_cstr: c"HIIT Trainer  |  Ajax Gym (Vice Beach)",
        bio_cstr: c"Vice Beach born and raised. Matching sets, gold hoops, and enough stamina to wear you out twice.",
        matched_cstr: c"You and Elena matched on Pester! Press A / Enter to message her on WhatUp!",
        model_key: 0x9958_2C97_4D63_C7FF,
        outfit_id: Some(0x6A27_3432),
        portrait_tex_id: PHOTO_ELENA,
        pickup_pos: GYM_AJAX_POS,
        pickup_area_name: "Ajax Gym in Vice Beach",
        nude_profile: FemaleNudeProfile::stripper(NIP_OLIVE_LATINA, AREO_WARM, 0, ITEM_GENITALS_OLIVE_LATINA),
        chat_opening_cstr: c"Hola babe ;) Elena from Pester! Just got done at Ajax Gym — wanna link?",
        chat_resp_cstr: c"Meet up with Elena!",
        chat_reply_crib_cstr: c"Say less! Heading right over to your place now ;)",
        chat_reply_spot_cstr: c"Pull up outside Ajax Gym on Vice Beach — I'm out front!",
    },
    // [12] Nia — Black, Venus Fitness (long braids + baby-blue matching gym set)
    PesterProfile {
        display_name: "Nia",
        display_name_cstr: c"Nia",
        card_name_cstr: c"Nia, 23",
        occupation_cstr: c"Athletic Model  |  Venus Fitness",
        bio_cstr: c"Thick thighs save lives. Fresh out of Venus Fitness looking for a guy who knows how to unwind properly.",
        matched_cstr: c"You and Nia matched on Pester! Press A / Enter to message her on WhatUp!",
        model_key: 0x7145_8D0B_04B4_3BE6,
        outfit_id: Some(0xDF92_C984),
        portrait_tex_id: PHOTO_NIA,
        pickup_pos: GYM_VENUS_POS,
        pickup_area_name: "Venus Fitness in Ocean Beach",
        nude_profile: FemaleNudeProfile::stripper(NIP_DEEP_BROWN, AREO_DEEP_A, 0, ITEM_GENITALS_DEEP_BROWN),
        chat_opening_cstr: c"Hey cutie ;) Nia from Pester! Still in my gym set at Venus Fitness — wanna hang?",
        chat_resp_cstr: c"Meet up with Nia!",
        chat_reply_crib_cstr: c"Ooh bet ;) On my way to your place right now!",
        chat_reply_spot_cstr: c"Come scoop me outside Venus Fitness in Ocean Beach!",
    },
    // [13] Sofia — Latina, Ajax Gym (white cap + glasses + white sports bra + burgundy leggings)
    PesterProfile {
        display_name: "Sofia",
        display_name_cstr: c"Sofia",
        card_name_cstr: c"Sofia, 25",
        occupation_cstr: c"Leg-Day Regular  |  Ajax Gym (Vice Beach)",
        bio_cstr: c"Post-workout glow and zero drama. Message me if you've got cold drinks and a comfortable bed.",
        matched_cstr: c"You and Sofia matched on Pester! Press A / Enter to message her on WhatUp!",
        model_key: 0x7145_8D0B_04B4_3BE6,
        outfit_id: Some(0x776B_7E8C),
        portrait_tex_id: PHOTO_SOFIA,
        pickup_pos: GYM_AJAX_POS,
        pickup_area_name: "Ajax Gym in Vice Beach",
        nude_profile: FemaleNudeProfile::stripper(NIP_OLIVE_LATINA, AREO_WARM, 0, ITEM_GENITALS_OLIVE_LATINA),
        chat_opening_cstr: c"Hey handsome ;) Sofia from Pester! Just finished my workout at Ajax Gym — free?",
        chat_resp_cstr: c"Meet up with Sofia!",
        chat_reply_crib_cstr: c"Heading right over to your crib now babe ;)",
        chat_reply_spot_cstr: c"Meet me outside Ajax Gym on Vice Beach — ready when you are!",
    },
    // [14] Gabriela — Latina, Venus Fitness (curly brunette + hot-pink cross-strap matching set)
    PesterProfile {
        display_name: "Gabriela",
        display_name_cstr: c"Gabriela",
        card_name_cstr: c"Gabriela, 24",
        occupation_cstr: c"Zumba & Sculpt  |  Venus Fitness",
        bio_cstr: c"Spicy, curvy, and always dressed in neon pink. Let's get a second workout in back at your place.",
        matched_cstr: c"You and Gabriela matched on Pester! Press A / Enter to message her on WhatUp!",
        model_key: 0x4693_EC1A_4F1D_EA29,
        outfit_id: Some(0x01DC_9805),
        portrait_tex_id: PHOTO_GABRIELA,
        pickup_pos: GYM_VENUS_POS,
        pickup_area_name: "Venus Fitness in Ocean Beach",
        nude_profile: FemaleNudeProfile::stripper(NIP_OLIVE_LATINA, AREO_WARM, 0, ITEM_GENITALS_OLIVE_LATINA),
        chat_opening_cstr: c"Hola ;) Gabriela from Pester! Ready for a private cardio session?",
        chat_resp_cstr: c"Meet up with Gabriela!",
        chat_reply_crib_cstr: c"Yes!! Pulling up to your crib in a minute ;)",
        chat_reply_spot_cstr: c"Come pick me up outside Venus Fitness in Ocean Beach!",
    },
    // [15] Skylar — Caucasian, Ocean Beach (pastel pink hair + boho yoga leggings)
    PesterProfile {
        display_name: "Skylar",
        display_name_cstr: c"Skylar",
        card_name_cstr: c"Skylar, 23",
        occupation_cstr: c"Beach Yoga  |  Ocean Beach",
        bio_cstr: c"Pink hair, ocean breeze, and ridiculous flexibility. Looking for someone spontaneous tonight.",
        matched_cstr: c"You and Skylar matched on Pester! Press A / Enter to message her on WhatUp!",
        model_key: 0x2018_23EA_D37C_AABA,
        outfit_id: Some(0x5D79_8C88),
        portrait_tex_id: PHOTO_SKYLAR,
        pickup_pos: SPOT_OCEAN_BEACH_POS,
        pickup_area_name: "Ocean Beach Boardwalk",
        nude_profile: FemaleNudeProfile::stripper(NIP_LIGHT_CAU, AREO_LIGHT, 0, ITEM_GENITALS_LIGHT_CAU),
        chat_opening_cstr: c"Heyyy ;) Skylar from Pester! Just wrapped beach yoga — wanna hang out?",
        chat_resp_cstr: c"Meet up with Skylar!",
        chat_reply_crib_cstr: c"Ooh yes! Heading over to your place right now ;)",
        chat_reply_spot_cstr: c"Come grab me by Ocean Beach Sixth & Harper!",
    },
    // [16] Tasha — Black, Dynamix Fitness (honey curls + coral frames + hot-pink gym set)
    PesterProfile {
        display_name: "Tasha",
        display_name_cstr: c"Tasha",
        card_name_cstr: c"Tasha, 24",
        occupation_cstr: c"Bootcamp Coach  |  Dynamix Fitness",
        bio_cstr: c"Curly crown, pearl choker, and serious curves. Swipe right if you can keep up with a real Vice City baddie.",
        matched_cstr: c"You and Tasha matched on Pester! Press A / Enter to message her on WhatUp!",
        model_key: 0x2018_23EA_D37C_AABA,
        outfit_id: Some(0x4A27_24E1),
        portrait_tex_id: PHOTO_TASHA,
        pickup_pos: GYM_DYNAMIX_POS,
        pickup_area_name: "Dynamix Fitness in Crosstown",
        nude_profile: FemaleNudeProfile::stripper(NIP_DEEP_BROWN, AREO_DEEP_A, 0, ITEM_GENITALS_DEEP_BROWN),
        chat_opening_cstr: c"Hey handsome ;) Tasha from Pester! Done coaching at Dynamix — trying to link?",
        chat_resp_cstr: c"Meet up with Tasha!",
        chat_reply_crib_cstr: c"Say no more baby, on my way to your crib now ;)",
        chat_reply_spot_cstr: c"Pull up outside Dynamix Fitness in Crosstown — I'm right out front!",
    },
    // [17] Zoe — Black, Ajax Gym (red curls + septum ring + black sports bra + streetwear cargos)
    PesterProfile {
        display_name: "Zoe",
        display_name_cstr: c"Zoe",
        card_name_cstr: c"Zoe, 23",
        occupation_cstr: c"Streetwear & Fitness  |  Ajax Gym",
        bio_cstr: c"Red curls, gold hoops, and zero chill. Down to ride around Vice City or go straight back to yours.",
        matched_cstr: c"You and Zoe matched on Pester! Press A / Enter to message her on WhatUp!",
        model_key: 0x3E2B_31C1_5C7B_D04D,
        outfit_id: Some(0x8003_9B09),
        portrait_tex_id: PHOTO_ZOE,
        pickup_pos: GYM_AJAX_POS,
        pickup_area_name: "Ajax Gym in Vice Beach",
        nude_profile: FemaleNudeProfile::stripper(NIP_DEEP_BROWN, AREO_DEEP_B, 0, ITEM_GENITALS_DEEP_BROWN),
        chat_opening_cstr: c"Yo handsome ;) Zoe from Pester. Chilling outside Ajax Gym — what's the move?",
        chat_resp_cstr: c"Meet up with Zoe!",
        chat_reply_crib_cstr: c"Bet ;) Heading right over to your place now!",
        chat_reply_spot_cstr: c"Scoop me outside Ajax Gym on Vice Beach — let's ride!",
    },
    // [18] Monique — Black, Dynamix Fitness (thick curvy + purple cropped tank + black leggings)
    PesterProfile {
        display_name: "Monique",
        display_name_cstr: c"Monique",
        card_name_cstr: c"Monique, 26",
        occupation_cstr: c"Powerlifting  |  Dynamix Fitness",
        bio_cstr: c"Heavy squats, thick hips, and sweet smile. Looking for a real one who loves curves and late nights.",
        matched_cstr: c"You and Monique matched on Pester! Press A / Enter to message her on WhatUp!",
        model_key: 0x5813_0CFE_9073_CD8A,
        outfit_id: Some(0x79B9_6817),
        portrait_tex_id: PHOTO_MONIQUE,
        pickup_pos: GYM_DYNAMIX_POS,
        pickup_area_name: "Dynamix Fitness in Crosstown",
        nude_profile: FemaleNudeProfile::stripper(NIP_DEEP_BROWN, AREO_DEEP_B, 0, ITEM_GENITALS_DEEP_BROWN),
        chat_opening_cstr: c"Hey baby ;) Monique from Pester! Just got done lifting at Dynamix — wanna chill?",
        chat_resp_cstr: c"Meet up with Monique!",
        chat_reply_crib_cstr: c"Mmm on my way over to your crib right now ;)",
        chat_reply_spot_cstr: c"Come pick me up outside Dynamix Fitness in Crosstown!",
    },
    // [19] Aanya — South Asian, Zenith Gym (long dark hair + electric royal-blue matching set)
    PesterProfile {
        display_name: "Aanya",
        display_name_cstr: c"Aanya",
        card_name_cstr: c"Aanya, 24",
        occupation_cstr: c"Physio & Pilates  |  Zenith Gym",
        bio_cstr: c"Great with my hands and even better company after hours. Swipe right if you need some tension relieved.",
        matched_cstr: c"You and Aanya matched on Pester! Press A / Enter to message her on WhatUp!",
        model_key: 0x5398_651F_C7A6_673A,
        outfit_id: Some(0xD214_FE83),
        portrait_tex_id: PHOTO_AANYA,
        pickup_pos: GYM_ZENITH_POS,
        pickup_area_name: "Zenith Gym in Downtown Vice City",
        nude_profile: FemaleNudeProfile::stripper(NIP_OLIVE_LATINA, AREO_WARM, 0, ITEM_GENITALS_OLIVE_LATINA),
        chat_opening_cstr: c"Hey handsome ;) Aanya from Pester! Just wrapped up at Zenith Gym — wanna meet up?",
        chat_resp_cstr: c"Meet up with Aanya!",
        chat_reply_crib_cstr: c"Heading straight over to your place now ;)",
        chat_reply_spot_cstr: c"Come scoop me outside Zenith Gym Downtown — see you soon!",
    },
];

// =================================================================================================
// Lucia's 12-Man Vice City Gym & Ocean Beach Pester Roster (Real `a_m_x_*` `mr1` Models)
// =================================================================================================

pub const MALE_PROFILE_COUNT: usize = 12;

// Verified stock male `CONTACT_*` portraits in `ttdb_ui.ttpf` (`mm3_64` seed=0):
const TEX_PESTER_M_MATEO: u64 = 0xC19C_356A_95CF_B8EC; // contact_cesar
const TEX_PESTER_M_DEVON: u64 = 0x8A7E_BB31_A66F_5013; // contact_kordell
const TEX_PESTER_M_LUKE: u64 = 0x0D99_3CE6_8188_A297; // contact_danny
const TEX_PESTER_M_RAFA: u64 = 0xD182_B8F6_821F_BE9B; // contact_yago
const TEX_PESTER_M_DARIUS: u64 = 0x9C05_25B9_1669_3BEA; // contact_tyrone
const TEX_PESTER_M_KENJI: u64 = 0x7E42_37A6_EA01_B407; // contact_kai
const TEX_PESTER_M_COLE: u64 = 0x4A8E_76C1_7338_CF83; // contact_zach
const TEX_PESTER_M_SANTI: u64 = 0x6A59_47F1_F51D_2737; // contact_santino
const TEX_PESTER_M_MARCUS: u64 = 0x8354_75D2_46C0_D639; // contact_jalen
const TEX_PESTER_M_NICO: u64 = 0xA626_B444_5A94_76A5; // contact_mattia
const TEX_PESTER_M_TARIQ: u64 = 0x23B6_670B_CC44_84D0; // contact_karim
const TEX_PESTER_M_DYLAN: u64 = 0xD5D1_4631_0BE1_155C; // contact_levi

pub const PESTER_MALE_PROFILES: [PesterProfile; MALE_PROFILE_COUNT] = [
    // [0] Mateo — Latino, Ocean Beach Swim (`a_m_x_aa_local_swim_mixed_high_00`, outfit 0x78E36BA3)
    PesterProfile {
        display_name: "Mateo",
        display_name_cstr: c"Mateo",
        card_name_cstr: c"Mateo, 26",
        occupation_cstr: c"Surf Instructor  |  Ocean Beach",
        bio_cstr: c"Morning waves, sunset drinks, and late-night company. Swipe right if you don't mind saltwater and strong hands.",
        matched_cstr: c"You and Mateo matched on Pester! Press A / Enter to message him on WhatUp!",
        model_key: 0x7138_15A9_15DB_4A0A, // a_m_x_aa_local_swim_mixed_high_00
        outfit_id: Some(0x78E3_6BA3),
        portrait_tex_id: TEX_PESTER_M_MATEO,
        pickup_pos: SPOT_OCEAN_BEACH_POS,
        pickup_area_name: "Ocean Beach Promenade",
        nude_profile: FemaleNudeProfile::lucia_default(),
        chat_opening_cstr: c"Hola guapa ;) Mateo from Pester! Just got off the water at Ocean Beach — wanna link up?",
        chat_resp_cstr: c"Meet up with Mateo!",
        chat_reply_crib_cstr: c"Grabbing a towel and heading straight to your place ;)",
        chat_reply_spot_cstr: c"Come scoop me on Ocean Beach Promenade — I'm right by the boardwalk!",
    },
    // [1] Devon — Black, Ajax Gym (`a_m_x_aa_activewear_sport_mixed_mid_00`, outfit 0x1F9D7095)
    PesterProfile {
        display_name: "Devon",
        display_name_cstr: c"Devon",
        card_name_cstr: c"Devon, 27",
        occupation_cstr: c"Personal Trainer  |  Ajax Gym",
        bio_cstr: c"6'2\" Vice Beach trainer. I'll push you past your limits in the gym and keep you up all night after.",
        matched_cstr: c"You and Devon matched on Pester! Press A / Enter to message him on WhatUp!",
        model_key: 0x4554_DD75_44D4_916D, // a_m_x_aa_activewear_sport_mixed_mid_00
        outfit_id: Some(0x1F9D_7095),
        portrait_tex_id: TEX_PESTER_M_DEVON,
        pickup_pos: GYM_AJAX_POS,
        pickup_area_name: "Ajax Gym on Vice Beach",
        nude_profile: FemaleNudeProfile::lucia_default(),
        chat_opening_cstr: c"Hey gorgeous ;) Devon from Pester. Just wrapped up my last session at Ajax Gym — free tonight?",
        chat_resp_cstr: c"Meet up with Devon!",
        chat_reply_crib_cstr: c"On my way to your place right now babe ;)",
        chat_reply_spot_cstr: c"Pull up outside Ajax Gym on Vice Beach — I'll hop right in.",
    },
    // [2] Luke — Caucasian, Venus Fitness (`a_m_x_aa_tourist_swim_mixed_high_00`, outfit 0xF5A157D8)
    PesterProfile {
        display_name: "Luke",
        display_name_cstr: c"Luke",
        card_name_cstr: c"Luke, 25",
        occupation_cstr: c"Lifeguard  |  South Beach",
        bio_cstr: c"Sun-tanned, laid-back, and off shift at sundown. Looking for a fiery Vice City local to show me around.",
        matched_cstr: c"You and Luke matched on Pester! Press A / Enter to message him on WhatUp!",
        model_key: 0x6711_F5AB_D530_E273, // a_m_x_aa_tourist_swim_mixed_high_00
        outfit_id: Some(0xF5A1_57D8),
        portrait_tex_id: TEX_PESTER_M_LUKE,
        pickup_pos: GYM_VENUS_POS,
        pickup_area_name: "Venus Fitness on South Beach",
        nude_profile: FemaleNudeProfile::lucia_default(),
        chat_opening_cstr: c"Hey ;) Luke from Pester! Just finished up near Venus Fitness — want some company?",
        chat_resp_cstr: c"Meet up with Luke!",
        chat_reply_crib_cstr: c"Heading over to your crib now ;)",
        chat_reply_spot_cstr: c"I'm out front of Venus Fitness on South Beach — come grab me!",
    },
    // [3] Rafa — Latino, Dynamix Fitness (`a_m_x_aa_activewear_sport_mixed_mid_00`, outfit 0xA2A7F6AC)
    PesterProfile {
        display_name: "Rafa",
        display_name_cstr: c"Rafa",
        card_name_cstr: c"Rafa, 28",
        occupation_cstr: c"Boxing Coach  |  Dynamix Fitness",
        bio_cstr: c"Crosstown boxer with heavy hands and a soft spot for Latina trouble. Let's skip the small talk.",
        matched_cstr: c"You and Rafa matched on Pester! Press A / Enter to message him on WhatUp!",
        model_key: 0x4554_DD75_44D4_916D,
        outfit_id: Some(0xA2A7_F6AC),
        portrait_tex_id: TEX_PESTER_M_RAFA,
        pickup_pos: GYM_DYNAMIX_POS,
        pickup_area_name: "Dynamix Fitness in Crosstown",
        nude_profile: FemaleNudeProfile::lucia_default(),
        chat_opening_cstr: c"Que pasa mami ;) Rafa from Pester. Just wrapped sparring at Dynamix — wanna link?",
        chat_resp_cstr: c"Meet up with Rafa!",
        chat_reply_crib_cstr: c"Headed straight to your door right now ;)",
        chat_reply_spot_cstr: c"Pull up outside Dynamix Fitness in Crosstown — waiting on you.",
    },
    // [4] Darius — Black, Hip-Hop Nightlife (`a_m_x_aa_hiphop_nightlife_mixed_mid_00`, outfit 0xCEAA4480)
    PesterProfile {
        display_name: "Darius",
        display_name_cstr: c"Darius",
        card_name_cstr: c"Darius, 29",
        occupation_cstr: c"Music Producer  |  Downtown",
        bio_cstr: c"Late studio nights, fast cars, and zero drama. Swipe right if you want a real man who knows how to please you.",
        matched_cstr: c"You and Darius matched on Pester! Press A / Enter to message him on WhatUp!",
        model_key: 0x5811_C765_9F82_FBAB, // a_m_x_aa_hiphop_nightlife_mixed_mid_00
        outfit_id: Some(0xCEAA_4480),
        portrait_tex_id: TEX_PESTER_M_DARIUS,
        pickup_pos: GYM_ZENITH_POS,
        pickup_area_name: "Zenith Gym in Downtown Vice City",
        nude_profile: FemaleNudeProfile::lucia_default(),
        chat_opening_cstr: c"Hey fine thing ;) Darius from Pester. Just left the studio Downtown — wanna chill?",
        chat_resp_cstr: c"Meet up with Darius!",
        chat_reply_crib_cstr: c"Sliding over to your place right now ;)",
        chat_reply_spot_cstr: c"Catch me right outside Zenith Gym Downtown.",
    },
    // [5] Kenji — Asian, Local Swim (`a_m_x_aa_local_swim_mixed_high_00`, outfit 0x239FC11D)
    PesterProfile {
        display_name: "Kenji",
        display_name_cstr: c"Kenji",
        card_name_cstr: c"Kenji, 26",
        occupation_cstr: c"Yacht Captain  |  Vice Beach",
        bio_cstr: c"Spent all day on the bay, now looking for somebody to spend the night with. Good vibes only.",
        matched_cstr: c"You and Kenji matched on Pester! Press A / Enter to message him on WhatUp!",
        model_key: 0x7138_15A9_15DB_4A0A,
        outfit_id: Some(0x239F_C11D),
        portrait_tex_id: TEX_PESTER_M_KENJI,
        pickup_pos: SPOT_OCEAN_BEACH_POS,
        pickup_area_name: "Ocean Beach Promenade",
        nude_profile: FemaleNudeProfile::lucia_default(),
        chat_opening_cstr: c"Hey ;) Kenji from Pester! Just docked by Ocean Beach — want to hang out?",
        chat_resp_cstr: c"Meet up with Kenji!",
        chat_reply_crib_cstr: c"Walking over to your crib now ;)",
        chat_reply_spot_cstr: c"I'm right on Ocean Beach Promenade — pull up!",
    },
    // [6] Cole — Caucasian, Local Swim Mid (`a_m_x_aa_local_swim_mixed_mid_00`, outfit 0x95D25BB2)
    PesterProfile {
        display_name: "Cole",
        display_name_cstr: c"Cole",
        card_name_cstr: c"Cole, 27",
        occupation_cstr: c"Jet Ski Guide  |  South Beach",
        bio_cstr: c"Sun, adrenaline, and zero strings attached. Tell me where to meet and I'm there.",
        matched_cstr: c"You and Cole matched on Pester! Press A / Enter to message him on WhatUp!",
        model_key: 0x0054_1A38_2367_6E19, // a_m_x_aa_local_swim_mixed_mid_00
        outfit_id: Some(0x95D2_5BB2),
        portrait_tex_id: TEX_PESTER_M_COLE,
        pickup_pos: GYM_VENUS_POS,
        pickup_area_name: "Venus Fitness on South Beach",
        nude_profile: FemaleNudeProfile::lucia_default(),
        chat_opening_cstr: c"Hey gorgeous ;) Cole from Pester. Off the water early — wanna meet up?",
        chat_resp_cstr: c"Meet up with Cole!",
        chat_reply_crib_cstr: c"On my way to your place right now ;)",
        chat_reply_spot_cstr: c"Come scoop me outside Venus Fitness South Beach.",
    },
    // [7] Santi — Latino, Tourist Nightlife (`a_m_x_aa_tourist_nightlife_mixed_mid_00`, outfit 0xD5933EE5)
    PesterProfile {
        display_name: "Santi",
        display_name_cstr: c"Santi",
        card_name_cstr: c"Santi, 30",
        occupation_cstr: c"Club Promoter  |  Vice Beach",
        bio_cstr: c"VIP tables all night, private afterparties till sunrise. Let's make bad decisions together.",
        matched_cstr: c"You and Santi matched on Pester! Press A / Enter to message him on WhatUp!",
        model_key: 0x91D8_F38C_8213_4E06, // a_m_x_aa_tourist_nightlife_mixed_mid_00
        outfit_id: Some(0xD593_3EE5),
        portrait_tex_id: TEX_PESTER_M_SANTI,
        pickup_pos: GYM_AJAX_POS,
        pickup_area_name: "Ajax Gym on Vice Beach",
        nude_profile: FemaleNudeProfile::lucia_default(),
        chat_opening_cstr: c"Hola linda ;) Santi from Pester. Ready to ditch the crowd and head to yours?",
        chat_resp_cstr: c"Meet up with Santi!",
        chat_reply_crib_cstr: c"Heading right over to your place now ;)",
        chat_reply_spot_cstr: c"Meet me right outside Ajax Gym on Vice Beach.",
    },
    // [8] Marcus — Black, Hip-Hop Nightlife (`a_m_x_aa_hiphop_nightlife_mixed_mid_00`, outfit 0xDCF8E11D)
    PesterProfile {
        display_name: "Marcus",
        display_name_cstr: c"Marcus",
        card_name_cstr: c"Marcus, 28",
        occupation_cstr: c"Bartender  |  Crosstown",
        bio_cstr: c"I pour stiff drinks and I don't miss. Swipe right if you want to get spoiled tonight.",
        matched_cstr: c"You and Marcus matched on Pester! Press A / Enter to message him on WhatUp!",
        model_key: 0x5811_C765_9F82_FBAB,
        outfit_id: Some(0xDCF8_E11D),
        portrait_tex_id: TEX_PESTER_M_MARCUS,
        pickup_pos: GYM_DYNAMIX_POS,
        pickup_area_name: "Dynamix Fitness in Crosstown",
        nude_profile: FemaleNudeProfile::lucia_default(),
        chat_opening_cstr: c"What's up beautiful ;) Marcus from Pester. Just got off shift — wanna link up?",
        chat_resp_cstr: c"Meet up with Marcus!",
        chat_reply_crib_cstr: c"On my way to your door now ;)",
        chat_reply_spot_cstr: c"Pull up outside Dynamix Fitness Crosstown.",
    },
    // [9] Nico — Caucasian/Med, Tourist Nightlife (`a_m_x_aa_tourist_nightlife_mixed_mid_00`, outfit 0xA3C15B42)
    PesterProfile {
        display_name: "Nico",
        display_name_cstr: c"Nico",
        card_name_cstr: c"Nico, 29",
        occupation_cstr: c"Model & Photographer  |  Ocean Beach",
        bio_cstr: c"In Vice City for the week and looking for a gorgeous woman to keep me busy.",
        matched_cstr: c"You and Nico matched on Pester! Press A / Enter to message him on WhatUp!",
        model_key: 0x91D8_F38C_8213_4E06,
        outfit_id: Some(0xA3C1_5B42),
        portrait_tex_id: TEX_PESTER_M_NICO,
        pickup_pos: SPOT_OCEAN_BEACH_POS,
        pickup_area_name: "Ocean Beach Promenade",
        nude_profile: FemaleNudeProfile::lucia_default(),
        chat_opening_cstr: c"Hey ;) Nico from Pester! Walking Ocean Beach right now — want to meet up?",
        chat_resp_cstr: c"Meet up with Nico!",
        chat_reply_crib_cstr: c"Heading straight to your place now ;)",
        chat_reply_spot_cstr: c"Come scoop me on Ocean Beach Promenade.",
    },
    // [10] Tariq — Middle Eastern/Tan, Activewear (`a_m_x_aa_activewear_sport_mixed_mid_00`, outfit 0x7C45A9E8)
    PesterProfile {
        display_name: "Tariq",
        display_name_cstr: c"Tariq",
        card_name_cstr: c"Tariq, 31",
        occupation_cstr: c"Architect  |  Downtown",
        bio_cstr: c"Work hard, lift heavy, play harder. Let's grab a drink or head straight back to your place.",
        matched_cstr: c"You and Tariq matched on Pester! Press A / Enter to message him on WhatUp!",
        model_key: 0x4554_DD75_44D4_916D,
        outfit_id: Some(0x7C45_A9E8),
        portrait_tex_id: TEX_PESTER_M_TARIQ,
        pickup_pos: GYM_ZENITH_POS,
        pickup_area_name: "Zenith Gym in Downtown Vice City",
        nude_profile: FemaleNudeProfile::lucia_default(),
        chat_opening_cstr: c"Hey stunning ;) Tariq from Pester. Just wrapped up at Zenith Gym — free now?",
        chat_resp_cstr: c"Meet up with Tariq!",
        chat_reply_crib_cstr: c"Headed straight over to your place now ;)",
        chat_reply_spot_cstr: c"Pull up outside Zenith Gym Downtown — I'll step right out.",
    },
    // [11] Dylan — Caucasian, Tourist Swim (`a_m_x_aa_tourist_swim_mixed_high_00`, outfit 0x23DD344F)
    PesterProfile {
        display_name: "Dylan",
        display_name_cstr: c"Dylan",
        card_name_cstr: c"Dylan, 24",
        occupation_cstr: c"Pro Wakeboarder  |  Vice Beach",
        bio_cstr: c"Endless stamina and always down for spontaneous nights. Message me first ;)",
        matched_cstr: c"You and Dylan matched on Pester! Press A / Enter to message him on WhatUp!",
        model_key: 0x6711_F5AB_D530_E273,
        outfit_id: Some(0x23DD_344F),
        portrait_tex_id: TEX_PESTER_M_DYLAN,
        pickup_pos: GYM_AJAX_POS,
        pickup_area_name: "Ajax Gym on Vice Beach",
        nude_profile: FemaleNudeProfile::lucia_default(),
        chat_opening_cstr: c"Hey ;) Dylan from Pester! Just got off the beach — want to spend tonight together?",
        chat_resp_cstr: c"Meet up with Dylan!",
        chat_reply_crib_cstr: c"On my way to your crib right now ;)",
        chat_reply_spot_cstr: c"Come pick me up outside Ajax Gym on Vice Beach!",
    },
];

const PESTER_MALE_NUDE_PROFILES: [MaleNudeProfile; MALE_PROFILE_COUNT] = [
    MaleNudeProfile::tan_latino(),  // [0] Mateo
    MaleNudeProfile::deep_brown(),  // [1] Devon
    MaleNudeProfile::caucasian(),   // [2] Luke
    MaleNudeProfile::tan_latino(),  // [3] Rafa
    MaleNudeProfile::deep_brown(),  // [4] Darius
    MaleNudeProfile::fair_asian(),  // [5] Kenji
    MaleNudeProfile::caucasian(),   // [6] Cole
    MaleNudeProfile::tan_latino(),  // [7] Santi
    MaleNudeProfile::deep_brown(),  // [8] Marcus
    MaleNudeProfile::caucasian(),   // [9] Nico
    MaleNudeProfile::tan_latino(),  // [10] Tariq
    MaleNudeProfile::caucasian(),   // [11] Dylan
];

static LUCIA_MODE: AtomicBool = AtomicBool::new(false);

#[inline]
pub fn is_lucia_mode() -> bool {
    LUCIA_MODE.load(Ordering::Acquire)
}

#[inline]
pub fn active_profiles() -> &'static [PesterProfile] {
    if is_lucia_mode() {
        &PESTER_MALE_PROFILES
    } else {
        &PESTER_PROFILES
    }
}

pub fn active_profile_to_companion_spec(idx: usize) -> CompanionSpec {
    let lucia = is_lucia_mode();
    let list = active_profiles();
    let i = idx.min(list.len() - 1);
    let mut spec = list[i].to_companion_spec(i);
    if lucia {
        spec.male_nude_profile = Some(PESTER_MALE_NUDE_PROFILES[i]);
    }
    spec
}

// =================================================================================================
// DataModel Hashes & Transitions (Verified Against `data.rpf/7586dd004de05e68.rpf`)
// =================================================================================================

// Native `UiDatingApp` DataModel hashes (`3e82adb79cb1e9d6.zmt` & `28ae7611505eb49f.zmt`)
pub const HASH_UI_DATING_APP: u32 = 0x22B1_C328; // CS_JOAAT("UiDatingApp")
const HASH_BACK_PROMPT_TEXT_LABEL: u32 = 0x4B77_7F51; // CS_JOAAT("_backPromptTextLabel")
const HASH_PROFILE_NAME_TEXT: u32 = 0xA6DD_A3CB; // CS_JOAAT("_profileNameText")
const HASH_OCCUPATION_TEXT: u32 = 0xEDA8_58F3; // CS_JOAAT("_occupationText")
const HASH_BIO_TEXT: u32 = 0x47E9_4F01; // CS_JOAAT("_bioText")
const HASH_MATCHED_TEXT: u32 = 0xF480_14C6; // CS_JOAAT("_matchedText")
const HASH_PROFILE_TILED_TEX_ID: u32 = 0xFD5B_009D; // CS_JOAAT("_profileTiledTextureId")
const HASH_FRONT_PROFILE_TILED_TEX_ID: u32 = 0x857E_791E; // CS_JOAAT("_frontProfileTiledTextureId")
const HASH_REAR_PROFILE_TILED_TEX_ID: u32 = 0x319A_7625; // CS_JOAAT("_rearProfileTiledTextureId")

// Native `app_tile` fields
const HASH_CELLPHONE_APP_ID: u32 = 0x6F05_0917; // CS_JOAAT("_cellphoneAppId")
const HASH_APP_TILED_TEX_ID: u32 = 0xB650_AEA9; // CS_JOAAT("_appTiledTextureId")
const HASH_IS_APP_ENABLED: u32 = 0xEA35_08CA; // CS_JOAAT("_isAppEnabled")
const HASH_NOTIFICATION_VISIBLE: u32 = 0xF43E_B017; // CS_JOAAT("_notificationVisible")
const HASH_TRIGGER_PULSE_ANIM: u32 = 0x5FEF_3696; // CS_JOAAT("_triggerPulseAnimation")

// Our registered DataModel root & embedded `PAR_TYPE_STRUCT` children
pub const HASH_ROOT_PESTER: u32 = 0x37EE_DA44; // CS_JOAAT("PesterRoot")
const HASH_STRUCT_PESTER_TILE: u32 = 0x3CCC_0232; // CS_JOAAT("PesterHomeTile")
const HASH_STRUCT_PESTER_DATING: u32 = 0x9A36_E4DF; // CS_JOAAT("PesterDatingApp")
pub const HASH_FIELD_PESTER_TILE: u32 = 0xB9ED_868A; // CS_JOAAT("_pesterTile")
const HASH_FIELD_DATING: u32 = 0x1AA6_B381; // CS_JOAAT("_dating")

/// Unique app ID for Pester's home screen tile (`CI_JOAAT("PESTER") = 0xD6DF_6B4A`), disjoint from
/// Fappages (`0x8E8B_4A97`) and all stock home screen apps.
pub const PESTER_APP_ID: u32 = 0xD6DF_6B4A;

// Cellphone `UIScriptEvent` & transition hashes (verified in `d24831fcada6f813.zmt` & `3e82adb79cb1e9d6.zmt`)
const EV_TYPE_ITEM_FOCUSED: u32 = 0x9847_50E7;
const EV_TYPE_ITEM_SELECTED: u32 = 0xB841_988C;
const EV_LAUNCH_FOCUSED_CI: u32 = 0xE15D_E0A1; // CI_JOAAT("LaunchFocusedApp")
const EV_LAUNCH_FOCUSED_CS: u32 = 0x9C7D_AD63; // CS_JOAAT("LaunchFocusedApp")
const EV_LIKE_CI: u32 = 0xAA1C_8D48; // CI_JOAAT("LIKE")
const EV_LIKE_CS: u32 = 0x2AE6_3171; // CS_JOAAT("LIKE")
const EV_DISLIKE_CI: u32 = 0xE23D_65CC; // CI_JOAAT("DISLIKE")
const EV_DISLIKE_CS: u32 = 0xBC28_44A5; // CS_JOAAT("DISLIKE")
const EV_EXIT_CI: u32 = 0x728E_4B44;
const EV_EXIT_CS: u32 = 0xBF6F_79CF;
const EV_TEMP_EXIT_CI: u32 = 0xDE4D_21CB;
const EV_TEMP_EXIT_CS: u32 = 0x15CA_731E;

const TRANS_TO_APP_DATING: u32 = 0xC1B3_C5BE; // CI_JOAAT("to_app_dating")
const TRANS_TO_DATING_APP_MATCH: u32 = 0x2540_5B31; // CI_JOAAT("to_dating_app_match")
const TRANS_EXIT_APP: u32 = 0xF3D4_D121; // CI_JOAAT("exit_app")

// Disjoint custom label hash range (`0xBEBE_5400..54FF`)
pub const TXT_PESTER_APP_NAME: u32 = 0xBEBE_5400;
const TXT_PESTER_BACK: u32 = 0xBEBE_5401;
const TXT_PESTER_NAME_BASE: u32 = 0xBEBE_5410; // +0..19 (WhatUp! / prompt display name)
const TXT_PESTER_CARD_NAME_BASE: u32 = 0xBEBE_5430; // +0..19 ("Valeria, 24")
const TXT_PESTER_OCC_BASE: u32 = 0xBEBE_5450; // +0..19
const TXT_PESTER_BIO_BASE: u32 = 0xBEBE_5470; // +0..19
const TXT_PESTER_MATCHED_BASE: u32 = 0xBEBE_5490; // +0..19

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
enum PesterView {
    Closed = 0,
    Swiping = 1,
    Matched = 2,
}

static ENABLED: AtomicBool = AtomicBool::new(true);
static UNLOCKED_CACHED: AtomicBool = AtomicBool::new(false);
static REGISTERED: AtomicBool = AtomicBool::new(false);
static REGISTERING: AtomicBool = AtomicBool::new(false);
static LOGGED_REG_FAIL: AtomicBool = AtomicBool::new(false);

static TILE_FOCUSED: AtomicBool = AtomicBool::new(false);
static VIEW_STATE: AtomicU8 = AtomicU8::new(PesterView::Closed as u8);
static ACTIVE_PROFILE_IDX: AtomicI32 = AtomicI32::new(0);
static PENDING_CARD_NOTIFY: AtomicBool = AtomicBool::new(false);
static PENDING_MATCH_NOTIFY: AtomicBool = AtomicBool::new(false);
static PESTER_PROMPT_SHOWN: AtomicBool = AtomicBool::new(false);
static MATCH_OPENED_AT_MS: AtomicU64 = AtomicU64::new(0);
static SWIPE_RETURNED_AT_MS: AtomicU64 = AtomicU64::new(0);
static MSG_INPUT_ARMED: AtomicBool = AtomicBool::new(false);
static LOGGED_REDIRECTS: AtomicU32 = AtomicU32::new(0);
static LOGGED_UNHANDLED: AtomicU32 = AtomicU32::new(0);

// =================================================================================================
// `rage::parStructure` ABI (Identical to Live-Verified `fappages.rs`)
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

#[repr(C, align(8))]
#[derive(Copy, Clone)]
struct DatingAppData {
    back_prompt_text_label: u32,
    profile_name_text: u32,
    occupation_text: u32,
    bio_text: u32,
    matched_text: u32,
    _pad: u32,
    profile_tiled_tex_id: u64,
    front_profile_tiled_tex_id: u64,
    rear_profile_tiled_tex_id: u64,
}

#[repr(C, align(8))]
struct PesterRootData {
    home_tile: HomeTileData,
    dating: DatingAppData,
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
struct DatingAppBlob {
    blob_flags: u8,
    member_count: u16,
    rel_offsets: [u16; 8],
    m_back_prompt: ParMemberStringData,
    m_profile_name: ParMemberStringData,
    m_occupation: ParMemberStringData,
    m_bio: ParMemberStringData,
    m_matched: ParMemberStringData,
    m_profile_tex: ParMemberStringData,
    m_front_tex: ParMemberStringData,
    m_rear_tex: ParMemberStringData,
}

impl DatingAppBlob {
    const fn new() -> Self {
        Self {
            blob_flags: 0,
            member_count: 8,
            rel_offsets: [
                core::mem::offset_of!(Self, m_back_prompt) as u16,
                core::mem::offset_of!(Self, m_profile_name) as u16,
                core::mem::offset_of!(Self, m_occupation) as u16,
                core::mem::offset_of!(Self, m_bio) as u16,
                core::mem::offset_of!(Self, m_matched) as u16,
                core::mem::offset_of!(Self, m_profile_tex) as u16,
                core::mem::offset_of!(Self, m_front_tex) as u16,
                core::mem::offset_of!(Self, m_rear_tex) as u16,
            ],
            m_back_prompt: ParMemberStringData::new(HASH_BACK_PROMPT_TEXT_LABEL, PAR_STR_SUBTYPE_HASH32, 0x0000),
            m_profile_name: ParMemberStringData::new(HASH_PROFILE_NAME_TEXT, PAR_STR_SUBTYPE_HASH32, 0x0000),
            m_occupation: ParMemberStringData::new(HASH_OCCUPATION_TEXT, PAR_STR_SUBTYPE_HASH32, 0x0000),
            m_bio: ParMemberStringData::new(HASH_BIO_TEXT, PAR_STR_SUBTYPE_HASH32, 0x0000),
            m_matched: ParMemberStringData::new(HASH_MATCHED_TEXT, PAR_STR_SUBTYPE_HASH32, 0x0000),
            m_profile_tex: ParMemberStringData::new(HASH_PROFILE_TILED_TEX_ID, PAR_STR_SUBTYPE_HASH64, 0x0002),
            m_front_tex: ParMemberStringData::new(HASH_FRONT_PROFILE_TILED_TEX_ID, PAR_STR_SUBTYPE_HASH64, 0x0002),
            m_rear_tex: ParMemberStringData::new(HASH_REAR_PROFILE_TILED_TEX_ID, PAR_STR_SUBTYPE_HASH64, 0x0002),
        }
    }
}

#[repr(C, packed)]
struct PesterRootBlob {
    blob_flags: u8,
    member_count: u16,
    rel_offsets: [u16; 2],
    m_home_tile: ParMemberStructData,
    m_dating: ParMemberStructData,
}

impl PesterRootBlob {
    const fn new() -> Self {
        Self {
            blob_flags: 0,
            member_count: 2,
            rel_offsets: [
                core::mem::offset_of!(Self, m_home_tile) as u16,
                core::mem::offset_of!(Self, m_dating) as u16,
            ],
            m_home_tile: ParMemberStructData::new_embedded(HASH_FIELD_PESTER_TILE),
            m_dating: ParMemberStructData::new_embedded(HASH_FIELD_DATING),
        }
    }
}

const _: () = {
    assert!(core::mem::size_of::<ParMemberSimpleData>() == 44);
    assert!(core::mem::size_of::<ParMemberStringData>() == 40);
    assert!(core::mem::size_of::<ParMemberStructData>() == 64);
    assert!(core::mem::offset_of!(UiDataModelPathBuf, hashes) == 0x10);
    assert!(core::mem::offset_of!(UiDataModelPathBuf, count) == 0xD0);
    assert!(core::mem::offset_of!(PathDataContext, path) == 0x10);
    assert!(core::mem::offset_of!(UiItemDesc, data_context) == 0x18);
    assert!(core::mem::offset_of!(UiItemDesc, template_hash) == 0x20);
};

// --- Static instances ---

static ROOT_DATA: SyncCell<PesterRootData> = SyncCell::new(PesterRootData {
    home_tile: HomeTileData {
        cellphone_app_id: PESTER_APP_ID,
        is_app_enabled: 1,
        app_tiled_tex_id: TEX_APP_ICON_DATING,
        notification_visible: 1,
        trigger_pulse_anim: 0,
        _pad: [0; 6],
    },
    dating: DatingAppData {
        back_prompt_text_label: TXT_PESTER_BACK,
        profile_name_text: TXT_PESTER_CARD_NAME_BASE,
        occupation_text: TXT_PESTER_OCC_BASE,
        bio_text: TXT_PESTER_BIO_BASE,
        matched_text: TXT_PESTER_MATCHED_BASE,
        _pad: 0,
        profile_tiled_tex_id: PHOTO_VALERIA,
        front_profile_tiled_tex_id: PHOTO_VALERIA,
        rear_profile_tiled_tex_id: TEX_CONTACT_JASON,
    },
});

static HOME_TILE_BLOB: SyncCell<HomeTileBlob> = SyncCell::new(HomeTileBlob::new());
static DATING_APP_BLOB: SyncCell<DatingAppBlob> = SyncCell::new(DatingAppBlob::new());
static ROOT_BLOB: SyncCell<PesterRootBlob> = SyncCell::new(PesterRootBlob::new());

static HOME_TILE_STATIC: SyncCell<ParStructureStaticData<5>> = SyncCell::new(ParStructureStaticData {
    par_struct: 0,
    blob_ptr: 0,
    struct_name_hash: HASH_STRUCT_PESTER_TILE,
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

static DATING_APP_STATIC: SyncCell<ParStructureStaticData<8>> = SyncCell::new(ParStructureStaticData {
    par_struct: 0,
    blob_ptr: 0,
    struct_name_hash: HASH_STRUCT_PESTER_DATING,
    struct_size: core::mem::size_of::<DatingAppData>() as u32,
    flags: 0x0180,
    member_offsets: [
        core::mem::offset_of!(DatingAppData, back_prompt_text_label) as u32,
        core::mem::offset_of!(DatingAppData, profile_name_text) as u32,
        core::mem::offset_of!(DatingAppData, occupation_text) as u32,
        core::mem::offset_of!(DatingAppData, bio_text) as u32,
        core::mem::offset_of!(DatingAppData, matched_text) as u32,
        core::mem::offset_of!(DatingAppData, profile_tiled_tex_id) as u32,
        core::mem::offset_of!(DatingAppData, front_profile_tiled_tex_id) as u32,
        core::mem::offset_of!(DatingAppData, rear_profile_tiled_tex_id) as u32,
    ],
});

static ROOT_STATIC: SyncCell<ParStructureStaticData<2>> = SyncCell::new(ParStructureStaticData {
    par_struct: 0,
    blob_ptr: 0,
    struct_name_hash: HASH_ROOT_PESTER,
    struct_size: core::mem::size_of::<PesterRootData>() as u32,
    flags: 0x0180,
    member_offsets: [
        core::mem::offset_of!(PesterRootData, home_tile) as u32,
        core::mem::offset_of!(PesterRootData, dating) as u32,
    ],
});

static OWN_ROOT_SP: SyncCell<SharedPtr16> = SyncCell::new(SharedPtr16 { ptr: 0, ctrl: 0 });

// =================================================================================================
// Public Lifecycle & Labels
// =================================================================================================

pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Release);
    if !on {
        close_pester_state();
    }
}

#[inline]
pub fn is_enabled() -> bool {
    ENABLED.load(Ordering::Acquire) && crate::is_enabled()
}

#[inline]
pub fn should_expose_pester() -> bool {
    is_enabled() && UNLOCKED_CACHED.load(Ordering::Acquire)
}

#[inline]
pub fn clear_tile_focus() {
    TILE_FOCUSED.store(false, Ordering::Release);
}

#[inline]
pub fn is_open() -> bool {
    VIEW_STATE.load(Ordering::Acquire) != PesterView::Closed as u8
}

#[inline]
pub fn wants_match_message_prompt() -> bool {
    VIEW_STATE.load(Ordering::Acquire) == PesterView::Matched as u8 && is_cellphone_active()
}

#[inline]
pub fn has_prompt_work() -> bool {
    wants_match_message_prompt() || PESTER_PROMPT_SHOWN.load(Ordering::Acquire)
}

pub fn active_match_prompt_label() -> Option<String> {
    if !wants_match_message_prompt() {
        return None;
    }
    let list = active_profiles();
    let idx = ACTIVE_PROFILE_IDX.load(Ordering::Acquire).clamp(0, (list.len() - 1) as i32) as usize;
    let p = &list[idx];
    Some(format!("Message {} on WhatUp!", p.display_name))
}

/// Runs safely on GTA 6's script thread under `RVA_NATIVES_LOCK` (`undress.rs::hook_unlock`) to
/// show/hide the native `"Message <Name> on WhatUp!"` `CUiPrompt` on `SCRN_App_Dating_Match`.
pub fn pump_prompt_script_thread_locked() {
    if let Some(lbl) = active_match_prompt_label() {
        crate::prompt::set_phone_book_prompt(Some(&lbl));
        PESTER_PROMPT_SHOWN.store(true, Ordering::Release);
    } else if PESTER_PROMPT_SHOWN.swap(false, Ordering::AcqRel) {
        if !crate::fappages::wants_book_prompt() {
            crate::prompt::set_phone_book_prompt(None);
        }
    }
}

/// Release-armed latch for messaging a match on `SCRN_App_Dating_Match` (KB+M & Controller).
pub fn step_match_message_input(now_ms: u64, any_held: bool, any_pressed: bool, prompt_triggered: bool) -> bool {
    if !wants_match_message_prompt() {
        MSG_INPUT_ARMED.store(false, Ordering::Release);
        return false;
    }
    let opened_at = MATCH_OPENED_AT_MS.load(Ordering::Acquire);
    if now_ms.saturating_sub(opened_at) < 260 {
        return false;
    }
    if !MSG_INPUT_ARMED.load(Ordering::Acquire) {
        if !any_held {
            MSG_INPUT_ARMED.store(true, Ordering::Release);
        }
        return false;
    }
    if any_pressed || prompt_triggered {
        MSG_INPUT_ARMED.store(false, Ordering::Release);
        return true;
    }
    false
}

fn sync_roster_for_protagonist(is_lucia: bool) {
    LUCIA_MODE.store(is_lucia, Ordering::Release);
    ACTIVE_PROFILE_IDX.store(0, Ordering::Release);
    let list = if is_lucia { &PESTER_MALE_PROFILES[..] } else { &PESTER_PROFILES[..] };
    for (i, p) in list.iter().enumerate() {
        let idx = i as u32;
        bbc_mods::pause_entries::set_label(TXT_PESTER_NAME_BASE + idx, Some(p.display_name_cstr));
        bbc_mods::pause_entries::set_label(TXT_PESTER_CARD_NAME_BASE + idx, Some(p.card_name_cstr));
        bbc_mods::pause_entries::set_label(TXT_PESTER_OCC_BASE + idx, Some(p.occupation_cstr));
        bbc_mods::pause_entries::set_label(TXT_PESTER_BIO_BASE + idx, Some(p.bio_cstr));
        bbc_mods::pause_entries::set_label(TXT_PESTER_MATCHED_BASE + idx, Some(p.matched_cstr));
    }
    load_profile_into_card(0);
}

/// Registers all static Pester profile labels via `bbc_mods::pause_entries`.
pub fn register_labels() {
    bbc_mods::pause_entries::set_label(TXT_PESTER_APP_NAME, Some(c"Pester"));
    bbc_mods::pause_entries::set_label(TXT_PESTER_BACK, Some(c"Back"));
    sync_roster_for_protagonist(is_lucia_mode());
}

fn close_pester_state() {
    let was_open = VIEW_STATE.swap(PesterView::Closed as u8, Ordering::AcqRel) != PesterView::Closed as u8;
    PENDING_CARD_NOTIFY.store(false, Ordering::Release);
    PENDING_MATCH_NOTIFY.store(false, Ordering::Release);
    MSG_INPUT_ARMED.store(false, Ordering::Release);
    if was_open {
        tracing::info!("intimacy/pester: closed Pester app cleanly");
    }
}

// =================================================================================================
// DataModel Registration (Runs Once on GTA 6 UI Thread)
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
            tracing::warn!("intimacy/pester: rw_attr vtable mismatch — aborting registration");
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
        let Some(tile_ps) =
            register_par_structure(b, HOME_TILE_STATIC.get(), HOME_TILE_BLOB.get() as *mut u8, rw_attr_ptr)
        else {
            REGISTERING.store(false, Ordering::Release);
            return false;
        };
        let Some(dating_ps) = register_par_structure(
            b,
            DATING_APP_STATIC.get(),
            DATING_APP_BLOB.get() as *mut u8,
            rw_attr_ptr,
        ) else {
            REGISTERING.store(false, Ordering::Release);
            return false;
        };

        let rb = ROOT_BLOB.get();
        core::ptr::write_unaligned(core::ptr::addr_of_mut!((*rb).m_home_tile.structure_ptr), tile_ps as u64);
        core::ptr::write_unaligned(core::ptr::addr_of_mut!((*rb).m_dating.structure_ptr), dating_ps as u64);

        let Some(root_ps) = register_par_structure(b, ROOT_STATIC.get(), rb as *mut u8, rw_attr_ptr) else {
            REGISTERING.store(false, Ordering::Release);
            return false;
        };

        bind_and_register_node(
            b,
            ui_mgr,
            HASH_ROOT_PESTER,
            root_ps,
            ROOT_DATA.get() as usize,
            OWN_ROOT_SP.get(),
        )
    };

    if ok {
        REGISTERED.store(true, Ordering::Release);
        tracing::info!("intimacy/pester: registered PesterRoot + UiDatingApp ({PROFILE_COUNT} Vice City profiles)");
    } else {
        tracing::warn!("intimacy/pester: failed to register PesterRoot DataModel");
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

// =================================================================================================
// Native Hooks Called Cleanly From `phone.rs`
// =================================================================================================

/// Injects our native Pester `app_tile` onto Jason's smartphone home screen (alongside Fappages!).
pub unsafe fn inject_homescreen_tile(b: usize, creator: usize, container: usize) {
    TILE_FOCUSED.store(false, Ordering::Release);
    if !should_expose_pester() || !ensure_registered_ui_thread() {
        return;
    }
    let count_before = unsafe { rd::<u32>(container + 0x16C).unwrap_or(0) };
    let mut ctx = PathDataContext {
        vtable: b + RVA_UI_PATH_DATA_CONTEXT_VTABLE,
        refcount: 1,
        _pad: 0,
        path: UiDataModelPathBuf::pair(HASH_ROOT_PESTER, HASH_FIELD_PESTER_TILE),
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
    tracing::info!("intimacy/pester: injected native Pester home screen tile (count {count_before} -> {count_after})");
}

#[inline]
fn is_pester_dating_prop(prop_hash: u32) -> bool {
    matches!(
        prop_hash,
        HASH_BACK_PROMPT_TEXT_LABEL
            | HASH_PROFILE_NAME_TEXT
            | HASH_OCCUPATION_TEXT
            | HASH_BIO_TEXT
            | HASH_MATCHED_TEXT
            | HASH_PROFILE_TILED_TEX_ID
            | HASH_FRONT_PROFILE_TILED_TEX_ID
            | HASH_REAR_PROFILE_TILED_TEX_ID
    )
}

/// Called from `phone.rs::hook_ui_datamodel_path_canonicalize`.
/// While Pester is open (`VIEW_STATE != Closed`), redirects `UiDatingApp.<prop>` to
/// `[PesterRoot, _dating, <prop>]` symmetrically for link & unlink.
pub unsafe fn maybe_redirect_dating_path(path_ptr: usize) -> bool {
    if !is_open() || !should_expose_pester() || !is_valid_ptr(path_ptr) {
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
    if h0 != HASH_UI_DATING_APP {
        return false;
    }
    let Some(h1) = (unsafe { rd::<u32>(span_ptr + 4) }) else {
        return false;
    };
    if !is_pester_dating_prop(h1) || !ensure_registered_ui_thread() {
        return false;
    }

    unsafe {
        let hashes_ptr = (path_ptr + 0x10) as *mut u32;
        core::ptr::write(hashes_ptr.add(0), HASH_ROOT_PESTER);
        core::ptr::write(hashes_ptr.add(1), HASH_FIELD_DATING);
        core::ptr::write(hashes_ptr.add(2), h1);
        core::ptr::write(path_ptr as *mut usize, hashes_ptr as usize);
        core::ptr::write((path_ptr + 0x08) as *mut usize, 3usize);
        core::ptr::write((path_ptr + 0xD0) as *mut i32, 3i32);
    }

    if LOGGED_REDIRECTS.load(Ordering::Relaxed) < 32 {
        LOGGED_REDIRECTS.fetch_add(1, Ordering::Relaxed);
        tracing::info!("intimacy/pester: routed UiDatingApp.{h1:#010x} -> PesterRoot._dating.{h1:#010x}");
    }
    true
}

fn load_profile_into_card(idx: usize) {
    let list = active_profiles();
    let idx = idx % list.len();
    let p = &list[idx];
    let rear_tex = if is_lucia_mode() { TEX_CONTACT_LUCIA } else { TEX_CONTACT_JASON };
    ACTIVE_PROFILE_IDX.store(idx as i32, Ordering::Release);
    unsafe {
        let root = &mut *ROOT_DATA.get();
        root.dating.back_prompt_text_label = TXT_PESTER_BACK;
        root.dating.profile_name_text = TXT_PESTER_CARD_NAME_BASE + idx as u32;
        root.dating.occupation_text = TXT_PESTER_OCC_BASE + idx as u32;
        root.dating.bio_text = TXT_PESTER_BIO_BASE + idx as u32;
        root.dating.matched_text = TXT_PESTER_MATCHED_BASE + idx as u32;
        root.dating.profile_tiled_tex_id = p.portrait_tex_id;
        root.dating.front_profile_tiled_tex_id = p.portrait_tex_id;
        root.dating.rear_profile_tiled_tex_id = rear_tex;
    }
    PENDING_CARD_NOTIFY.store(true, Ordering::Release);
}

#[inline]
fn is_exit_event_hash(h: u32) -> bool {
    matches!(h, EV_EXIT_CI | EV_EXIT_CS | EV_TEMP_EXIT_CI | EV_TEMP_EXIT_CS)
}

#[inline]
fn is_like_event_hash(h: u32) -> bool {
    matches!(h, EV_LIKE_CI | EV_LIKE_CS)
}

#[inline]
fn is_dislike_event_hash(h: u32) -> bool {
    matches!(h, EV_DISLIKE_CI | EV_DISLIKE_CS)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SwipeAction {
    Ignore,
    Like,
    Dislike,
    Exit,
}

/// Pure classifier for `app_dating_main` (`PesterView::Swiping`) events (unit-tested offline).
fn classify_swipe_event(event_hash: u32, hash_param: u32) -> SwipeAction {
    if is_exit_event_hash(hash_param) || is_exit_event_hash(event_hash) {
        return SwipeAction::Exit;
    }
    if is_like_event_hash(hash_param) || is_like_event_hash(event_hash) {
        return SwipeAction::Like;
    }
    if is_dislike_event_hash(hash_param) || is_dislike_event_hash(event_hash) {
        return SwipeAction::Dislike;
    }
    SwipeAction::Ignore
}

/// Handles `CELLPHONE` channel `UIScriptEvent`s for Pester home tile, swipe deck, and match screen.
/// Returns `true` if the event was consumed by Pester (caller should NOT pass it to vanilla).
pub fn handle_cellphone_event(event_hash: u32, hash_param: u32) -> bool {
    if !should_expose_pester() {
        return false;
    }

    let view = VIEW_STATE.load(Ordering::Acquire);

    // 1. Home screen focus & launch for our Pester tile (`PESTER_APP_ID`)
    if view == PesterView::Closed as u8 {
        if event_hash == EV_TYPE_ITEM_FOCUSED {
            if hash_param == PESTER_APP_ID {
                crate::fappages::clear_tile_focus();
                TILE_FOCUSED.store(true, Ordering::Release);
                crate::fappages::set_custom_home_banner(Some(TXT_PESTER_APP_NAME));
                tracing::info!("intimacy/pester: home screen tile focused (Pester) -> refreshing native app name banner");
                return true;
            } else if TILE_FOCUSED.swap(false, Ordering::AcqRel) {
                // Only clear banner if focus did not jump directly to Fappages (Fappages will set its own banner).
                if hash_param != crate::fappages::FAPPAGES_APP_ID {
                    crate::fappages::set_custom_home_banner(None);
                }
            }
            return false;
        }
        let is_launch = hash_param == EV_LAUNCH_FOCUSED_CI
            || hash_param == EV_LAUNCH_FOCUSED_CS
            || event_hash == EV_LAUNCH_FOCUSED_CI
            || event_hash == EV_LAUNCH_FOCUSED_CS;
        let is_direct_click = event_hash == EV_TYPE_ITEM_SELECTED && hash_param == PESTER_APP_ID;
        if (is_launch && TILE_FOCUSED.load(Ordering::Acquire)) || is_direct_click {
            if ensure_registered_ui_thread() {
                TILE_FOCUSED.store(false, Ordering::Release);
                crate::fappages::set_custom_home_banner(None);
                let list = active_profiles();
                let cur = ACTIVE_PROFILE_IDX.load(Ordering::Acquire).clamp(0, (list.len() - 1) as i32) as usize;
                load_profile_into_card(cur);
                VIEW_STATE.store(PesterView::Swiping as u8, Ordering::Release);
                let ok = request_cellphone_transition(TRANS_TO_APP_DATING);
                tracing::info!(
                    "intimacy/pester: launched Pester dating app on profile #{cur} '{}' via to_app_dating (ok={ok})",
                    list[cur].display_name
                );
                return true;
            }
        }
        return false;
    }

    // 2. Inside Pester Swipe Deck (`app_dating_main`)
    if view == PesterView::Swiping as u8 {
        let list = active_profiles();
        let cur = ACTIVE_PROFILE_IDX.load(Ordering::Acquire).clamp(0, (list.len() - 1) as i32) as usize;
        match classify_swipe_event(event_hash, hash_param) {
            SwipeAction::Dislike => {
                let next = (cur + 1) % list.len();
                load_profile_into_card(next);
                tracing::info!(
                    "intimacy/pester: DISLIKE '{}' -> showing profile #{next} '{}'",
                    list[cur].display_name,
                    list[next].display_name
                );
                return true;
            }
            SwipeAction::Like => {
                let now = crate::now_ms();
                if now.saturating_sub(SWIPE_RETURNED_AT_MS.load(Ordering::Acquire)) < 250 {
                    return true;
                }
                load_profile_into_card(cur);
                PENDING_MATCH_NOTIFY.store(true, Ordering::Release);
                MATCH_OPENED_AT_MS.store(now, Ordering::Release);
                MSG_INPUT_ARMED.store(false, Ordering::Release);
                VIEW_STATE.store(PesterView::Matched as u8, Ordering::Release);
                let ok = request_cellphone_transition(TRANS_TO_DATING_APP_MATCH);
                tracing::info!(
                    "intimacy/pester: IT'S A MATCH with #{cur} '{}' -> to_dating_app_match (ok={ok})",
                    list[cur].display_name
                );
                return true;
            }
            SwipeAction::Exit => {
                close_pester_state();
                let ok = request_cellphone_transition(TRANS_EXIT_APP);
                tracing::info!("intimacy/pester: exited Pester swipe deck -> exit_app (ok={ok})");
                return true;
            }
            SwipeAction::Ignore => {
                if LOGGED_UNHANDLED.fetch_add(1, Ordering::Relaxed) < 24 {
                    tracing::info!(
                        "intimacy/pester: swiping unhandled event ev={event_hash:#010x} param={hash_param:#010x}"
                    );
                }
                return false;
            }
        }
    }

    // 3. Inside Pester Match Screen (`app_dating_match`)
    if view == PesterView::Matched as u8 {
        if is_exit_event_hash(hash_param) || is_exit_event_hash(event_hash) {
            MSG_INPUT_ARMED.store(false, Ordering::Release);
            SWIPE_RETURNED_AT_MS.store(crate::now_ms(), Ordering::Release);
            let list = active_profiles();
            let cur = ACTIVE_PROFILE_IDX.load(Ordering::Acquire).clamp(0, (list.len() - 1) as i32) as usize;
            let next = (cur + 1) % list.len();
            load_profile_into_card(next);
            VIEW_STATE.store(PesterView::Swiping as u8, Ordering::Release);
            // Verified in `d24831fcada6f813.zmt`: `app_dating_match`'s LinkMap maps `to_dating_app_match` -> `^` (`app_dating_main`).
            let ok = request_cellphone_transition(TRANS_TO_DATING_APP_MATCH);
            tracing::info!(
                "intimacy/pester: back from match screen -> returning to swipe deck on #{next} '{}' (ok={ok})",
                list[next].display_name
            );
            return true;
        }
        return false;
    }

    false
}

/// Called from `lib.rs::tick_frame` when the player activates `"Message <Name> on WhatUp!"`
/// on `SCRN_App_Dating_Match`. Closes Pester cleanly and opens their free WhatUp! chatroom!
pub fn on_match_message_triggered() {
    if VIEW_STATE.load(Ordering::Acquire) != PesterView::Matched as u8 {
        return;
    }
    let list = active_profiles();
    let idx = ACTIVE_PROFILE_IDX.load(Ordering::Acquire).clamp(0, (list.len() - 1) as i32) as usize;
    close_pester_state();
    crate::phone::open_pester_match_chat(idx);
    tracing::info!(
        "intimacy/pester: 'Message on WhatUp!' triggered for match #{idx} '{}' -> opening native WhatUp! chat",
        list[idx].display_name
    );
}

/// Per-frame main-thread tick (called right after `fappages::tick()`).
pub fn tick() {
    if !is_enabled() {
        UNLOCKED_CACHED.store(false, Ordering::Release);
        close_pester_state();
        return;
    }

    let player_ped = local_player_ped().filter(|&p| is_ped_live(p));
    let protag = player_ped.and_then(|_| active_protagonist());
    let unlocked = protag.is_some() && !is_on_mission();
    if let Some(p) = protag {
        let want_lucia = p == ActiveProtagonist::Lucia;
        if want_lucia != LUCIA_MODE.load(Ordering::Acquire) {
            close_pester_state();
            sync_roster_for_protagonist(want_lucia);
            tracing::info!(
                "intimacy/pester: switched active roster -> {} ({} profiles)",
                if want_lucia { "Lucia (Men)" } else { "Jason (Women)" },
                active_profiles().len(),
            );
        }
    }
    let prev = UNLOCKED_CACHED.swap(unlocked, Ordering::AcqRel);
    if unlocked != prev {
        tracing::info!("intimacy/pester: gate state -> unlocked={unlocked}");
    }
    if !unlocked {
        TILE_FOCUSED.store(false, Ordering::Release);
        close_pester_state();
        return;
    }

    if !is_cellphone_active() {
        if TILE_FOCUSED.swap(false, Ordering::AcqRel) {
            crate::fappages::set_custom_home_banner(None);
        }
        if is_open() {
            close_pester_state();
        }
    }

    if PENDING_CARD_NOTIFY.swap(false, Ordering::AcqRel) && is_open() {
        notify_datamodel_property(&[HASH_ROOT_PESTER, HASH_FIELD_DATING, HASH_PROFILE_TILED_TEX_ID]);
        notify_datamodel_property(&[HASH_ROOT_PESTER, HASH_FIELD_DATING, HASH_PROFILE_NAME_TEXT]);
        notify_datamodel_property(&[HASH_ROOT_PESTER, HASH_FIELD_DATING, HASH_OCCUPATION_TEXT]);
        notify_datamodel_property(&[HASH_ROOT_PESTER, HASH_FIELD_DATING, HASH_BIO_TEXT]);
    }
    if PENDING_MATCH_NOTIFY.swap(false, Ordering::AcqRel) && is_open() {
        notify_datamodel_property(&[HASH_ROOT_PESTER, HASH_FIELD_DATING, HASH_FRONT_PROFILE_TILED_TEX_ID]);
        notify_datamodel_property(&[HASH_ROOT_PESTER, HASH_FIELD_DATING, HASH_REAR_PROFILE_TILED_TEX_ID]);
        notify_datamodel_property(&[HASH_ROOT_PESTER, HASH_FIELD_DATING, HASH_MATCHED_TEXT]);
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
    fn pester_datamodel_and_transition_hashes_match_verified_game_strings() {
        assert_eq!(HASH_UI_DATING_APP, joaat_cs("UiDatingApp"));
        assert_eq!(HASH_BACK_PROMPT_TEXT_LABEL, joaat_cs("_backPromptTextLabel"));
        assert_eq!(HASH_PROFILE_NAME_TEXT, joaat_cs("_profileNameText"));
        assert_eq!(HASH_OCCUPATION_TEXT, joaat_cs("_occupationText"));
        assert_eq!(HASH_BIO_TEXT, joaat_cs("_bioText"));
        assert_eq!(HASH_MATCHED_TEXT, joaat_cs("_matchedText"));
        assert_eq!(HASH_PROFILE_TILED_TEX_ID, joaat_cs("_profileTiledTextureId"));
        assert_eq!(HASH_FRONT_PROFILE_TILED_TEX_ID, joaat_cs("_frontProfileTiledTextureId"));
        assert_eq!(HASH_REAR_PROFILE_TILED_TEX_ID, joaat_cs("_rearProfileTiledTextureId"));
        assert_eq!(HASH_ROOT_PESTER, joaat_cs("PesterRoot"));
        assert_eq!(HASH_STRUCT_PESTER_TILE, joaat_cs("PesterHomeTile"));
        assert_eq!(HASH_STRUCT_PESTER_DATING, joaat_cs("PesterDatingApp"));
        assert_eq!(HASH_FIELD_PESTER_TILE, joaat_cs("_pesterTile"));
        assert_eq!(HASH_FIELD_DATING, joaat_cs("_dating"));
        assert_eq!(PESTER_APP_ID, joaat_ci("PESTER"));
        assert_eq!(TRANS_TO_APP_DATING, joaat_ci("to_app_dating"));
        assert_eq!(TRANS_TO_DATING_APP_MATCH, joaat_ci("to_dating_app_match"));
        assert_eq!(TRANS_EXIT_APP, joaat_ci("exit_app"));
        assert_eq!(EV_LIKE_CI, joaat_ci("LIKE"));
        assert_eq!(EV_LIKE_CS, joaat_cs("LIKE"));
        assert_eq!(EV_DISLIKE_CI, joaat_ci("DISLIKE"));
        assert_eq!(EV_DISLIKE_CS, joaat_cs("DISLIKE"));
        assert_ne!(PESTER_APP_ID, crate::fappages::FAPPAGES_APP_ID);
    }

    #[test]
    fn swipe_classifier_handles_like_dislike_and_exit_cleanly() {
        assert_eq!(classify_swipe_event(EV_TYPE_ITEM_SELECTED, EV_LIKE_CI), SwipeAction::Like);
        assert_eq!(classify_swipe_event(EV_LIKE_CS, 0), SwipeAction::Like);
        assert_eq!(classify_swipe_event(EV_TYPE_ITEM_SELECTED, EV_DISLIKE_CI), SwipeAction::Dislike);
        assert_eq!(classify_swipe_event(EV_DISLIKE_CS, 0), SwipeAction::Dislike);
        assert_eq!(classify_swipe_event(EV_TYPE_ITEM_SELECTED, EV_EXIT_CI), SwipeAction::Exit);
        assert_eq!(classify_swipe_event(EV_TYPE_ITEM_SELECTED, 0x1234_5678), SwipeAction::Ignore);
    }

    #[test]
    fn all_20_pester_profiles_are_free_and_unique() {
        let mut seen_photos = std::collections::HashSet::new();
        let mut seen_outfits = std::collections::HashSet::new();
        for (i, p) in PESTER_PROFILES.iter().enumerate() {
            assert_ne!(p.model_key, 0, "profile {i} missing model_key");
            assert!(p.outfit_id.is_some(), "profile {i} missing outfit_id");
            assert!(seen_photos.insert(p.portrait_tex_id), "duplicate portrait tex on profile {i}");
            assert!(seen_outfits.insert((p.model_key, p.outfit_id.unwrap())), "duplicate ped/outfit on profile {i}");
            let spec = p.to_companion_spec(i);
            assert_eq!(spec.rate_usd, 0, "Pester date {} must be free ($0)", p.display_name);
            assert!(!spec.is_mandy_bootycall);
            assert!(!spec.requires_pipework);
        }
        assert_eq!(PESTER_MALE_PROFILES.len(), MALE_PROFILE_COUNT);
        let mut seen_male_outfits = std::collections::HashSet::new();
        for (i, p) in PESTER_MALE_PROFILES.iter().enumerate() {
            assert_ne!(p.model_key, 0, "male profile {i} missing model_key");
            assert_ne!(p.portrait_tex_id, 0, "male profile {i} missing portrait");
            assert!(p.outfit_id.is_some(), "male profile {i} missing outfit_id");
            assert!(
                seen_male_outfits.insert((p.model_key, p.outfit_id.unwrap())),
                "duplicate male ped/outfit on profile {i}"
            );
            let prof = PESTER_MALE_NUDE_PROFILES[i];
            assert!(!prof.is_jason && prof.genitals != 0, "male profile {i} missing male genital profile");
        }
    }
}
