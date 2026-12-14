//! 100% Native GTA 6 Smartphone Integration for Mandy Bootycall (`app_contacts` + `app_text_messenger`).
//!
//! Zero savegame mutation, zero GC script heap mutation, zero fake UI fallbacks:
//! - Gates Mandy's phone availability strictly at the runtime UI layer on:
//!   1. `uiUnlockEvaluatorMission::Evaluate(0, 0xC851_3199)` (`com_kbos_neighb` / Pipework completed)
//!   2. Local player is Jason (`is_jason_ped`)
//!   3. Free-roam only (`!is_on_mission()`, `[CProgressionMgr + 0x78] == 0`)
//! - Registers real Rockstar `rage::parStructure` + `CParDataModelNode` roots once on GTA 6's UI thread
//!   (`IntimacyMandyContact`, `IntimacyMandyConv`, `IntimacyMandyMsg0..3`, `IntimacyMandyBody0..3`,
//!   `IntimacyMandyResp0`) via `parStructure::RegisterStatic` (`0x140C884B0`), `CreateParDataModelNode`
//!   (`0x1414E7310`), `CParDataModelNode::Bind` (`0x141B18240`), and `UIDataModelMgr::RegisterRoot` (`0x141B18260`).
//! - Injects Mandy natively into `UiContactsApp._contactsDataList` and `UiTextMessengerApp._conversationsDataList`
//!   by detouring `rage::fwuiUIItemCreatorConversion::OnFullRefresh` (`0x14100C570`) and appending at the
//!   end of the container via `CreateAndInsertUIItem` (`0x141998390`) — preserving all vanilla contact and
//!   conversation indices 100% intact.
//! - Intercepts `UIScriptEventMgr::PushEvent` (`0x141B96760`) on channel `CELLPHONE` strictly for Mandy's
//!   unique `_objectId` (`0x4D41_4E44`) and native selectable WhatUp! `Response` bubble `_uId` (`0x4D41_5231`),
//!   playing GTA 6's authentic `Text_Alert` chime (`Phone_SoundSet_Default`) via `PlaySoundFrontend` (`0x1443DD870`).

use std::cell::{Cell, UnsafeCell};
use std::ffi::CStr;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU8, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use crate::math::Vec3;
use crate::rva::{
    JASON_MODEL_KEY, MissionProbeSnapshot, RVA_CREATE_PAR_DATAMODEL_NODE, RVA_HASH64_NS, RVA_PAR_ATTR_BINDING_RW,
    RVA_PAR_ATTR_BINDING_RW_VTABLE, RVA_PAR_DATAMODEL_BIND, RVA_PAR_MANAGER_PTR, RVA_PAR_REGISTER_STATIC,
    RVA_UI_DATAMODEL_BUILD_PATH, RVA_UI_DATAMODEL_MGR_PTR, RVA_UI_DATAMODEL_NOTIFY_PROP,
    RVA_UI_DATAMODEL_REGISTER_ROOT, RVA_UI_GET_CONTAINER_IFACE_ID, RVA_UI_ITEM_CREATOR_CLEAR_ITEMS,
    RVA_UI_ITEM_CREATOR_CREATE_ITEM, RVA_UI_PATH_DATA_CONTEXT_VTABLE, base, is_cellphone_active,
    is_jason_ped, is_lucia_ped, is_on_mission, is_ped_live, is_pipework_completed, is_valid_ptr, local_player_ped,
    play_text_alert_sound, probe_mission_candidates, rd, request_cellphone_transition,
};
use crate::undress::{FemaleNudeProfile, MaleNudeProfile};

pub static ORIG_UI_ITEM_CREATOR_FULL_REFRESH: AtomicUsize = AtomicUsize::new(0);
pub static ORIG_UI_ITEM_CREATOR_COLL_CHANGED: AtomicUsize = AtomicUsize::new(0);
pub static ORIG_UI_OBJ_TEMPLATE_FULL_REFRESH: AtomicUsize = AtomicUsize::new(0);
pub static ORIG_UI_DATAMODEL_PATH_CANONICALIZE: AtomicUsize = AtomicUsize::new(0);
pub static ORIG_UI_SCRIPT_EVENT_PUSH: AtomicUsize = AtomicUsize::new(0);

// --- Stock GTA 6 hashes verified directly from `data.rpf` (`7586dd004de05e68.rpf` & `american.rpf`) ---
/// Stock localized string `"Mandy"` in `american.rpf`.
pub const HASH_LABEL_MANDY: u32 = 0x2CF6_1041;

/// DataModel root & property CS-JOAAT hashes.
const HASH_UI_CONTACTS_APP: u32 = 0xC863_AC9E; // CS_JOAAT("UiContactsApp")
const HASH_CONTACTS_DATA_LIST: u32 = 0x08E2_EDBA; // CS_JOAAT("_contactsDataList")

const HASH_UI_TEXT_MESSENGER_APP: u32 = 0xFACE_6FBE; // CS_JOAAT("UiTextMessengerApp")
const HASH_CONVERSATIONS_DATA_LIST: u32 = 0xB00A_3B5E; // CS_JOAAT("_conversationsDataList")
const HASH_CONVERSATION_VIEW_DATA_LIST: u32 = 0x6914_D740; // CS_JOAAT("_conversationViewDataList")
const HASH_CONVERSATION_VIEW_IS_TYPING: u32 = 0x3C91_65CC; // CS_JOAAT("_conversationViewIsTyping")
const HASH_GROUP_MEMBER_COUNT: u32 = 0x7CEC_D7BD; // CS_JOAAT("_groupMemberCount")
const HASH_ACCEPT_PROMPT_LABEL: u32 = 0x4F42_49EF; // CS_JOAAT("_acceptPromptLabel")
const HASH_ACCEPT_PROMPT_VISIBILITY: u32 = 0x1488_AF49; // CS_JOAAT("_acceptPromptVisibility")
const HASH_BACK_PROMPT_LABEL: u32 = 0xC8B7_F3BE; // CS_JOAAT("_backPromptLabel")
const HASH_ENABLE_INPUTS: u32 = 0x7199_36F2; // CS_JOAAT("_enableInputs")

// Item DataModel member CS-JOAAT hashes
const HASH_OBJECT_ID: u32 = 0x3F76_48D4; // CS_JOAAT("_objectId")
const HASH_CONTACT_NAME_LABEL: u32 = 0x5067_F600; // CS_JOAAT("_contactNameLabel")
const HASH_CONTACT_ICON_TEX_ID: u32 = 0x4EE4_707D; // CS_JOAAT("_contactIconTiledTextureId")
const HASH_NEW_CONTACT_VISIBLE: u32 = 0x7AAB_EA23; // CS_JOAAT("_newContactVisible")

const HASH_HAS_UNREAD_MESSAGES: u32 = 0x03E5_94BD; // CS_JOAAT("_hasUnreadMessages")
const HASH_ICON_TILED_TEX_ID: u32 = 0xF104_43C6; // CS_JOAAT("_iconTiledTextureId")
const HASH_HEADER_LABEL: u32 = 0x93F1_7AA6; // CS_JOAAT("_headerLabel")
const HASH_HEADER_RAW_TEXT: u32 = 0x9CA0_BD54; // CS_JOAAT("_headerRawText")
const HASH_BODY_LABEL: u32 = 0x918E_6D3E; // CS_JOAAT("_bodyLabel")
const HASH_BODY_RAW_TEXT: u32 = 0x839A_6092; // CS_JOAAT("_bodyRawText")
const HASH_SHOW_APP_ICON: u32 = 0xBC54_19D1; // CS_JOAAT("_showAppIcon")

const HASH_UID: u32 = 0x3E73_8A0D; // CS_JOAAT("_uId")
const HASH_SHOW_SENDER: u32 = 0xCBA6_3599; // CS_JOAAT("_showSender")
const HASH_SENDER_NAME: u32 = 0xA433_09D0; // CS_JOAAT("_senderName")
const HASH_SENDER_COLOR_INDEX: u32 = 0x3E0C_FD89; // CS_JOAAT("_senderColorIndex")
const HASH_SENDER_TILED_TEX_ID: u32 = 0xF7E4_7244; // CS_JOAAT("_senderTiledTextureId")
const HASH_IS_END_OF_BLOCK: u32 = 0x989B_F6BF; // CS_JOAAT("_isEndOfBlock")
const HASH_DYNAMIC_CONTENT_LIST: u32 = 0xD405_7215; // CS_JOAAT("_dynamicContentList")

const HASH_PRIMARY_TEXT: u32 = 0x99D9_E34E; // CS_JOAAT("_primaryText")
const HASH_PRIMARY_RAW_TEXT: u32 = 0xD356_E051; // CS_JOAAT("_primaryRawText")

const HASH_RESPONSE_TEXT: u32 = 0x4A99_0DEB; // CS_JOAAT("_responseText")
const HASH_RESPONSE_RAW_TEXT: u32 = 0x958B_F39F; // CS_JOAAT("_responseRawText")

// DataTemplate lookup keys (checked both CS & CI against live `DataTemplates` SwissTable)
const HASH_TPL_INCOMING_CS: u32 = 0xA51F_28D6; // CS_JOAAT("IncomingMessage")
const HASH_TPL_INCOMING_CI: u32 = 0xAF22_8F9C; // CI_JOAAT("IncomingMessage")
const HASH_TPL_OUTGOING_CS: u32 = 0x6851_355F; // CS_JOAAT("OutgoingMessage")
const HASH_TPL_OUTGOING_CI: u32 = 0x0CB3_592C; // CI_JOAAT("OutgoingMessage")
const HASH_TPL_RESPONSE_CS: u32 = 0x3186_3B16; // CS_JOAAT("Response")
const HASH_TPL_RESPONSE_CI: u32 = 0x1219_DB73; // CI_JOAAT("Response")
const HASH_TPL_BODYTEXT_CS: u32 = 0xEE5C_C3BD; // CS_JOAAT("BodyText")
const HASH_TPL_BODYTEXT_CI: u32 = 0xB4B8_174D; // CI_JOAAT("BodyText")

// Our single registered parent DataModel root (`IntimacyMandyRoot`) + embedded `PAR_TYPE_STRUCT` field hashes.
// Wrapping every item struct as a `PAR_TYPE_STRUCT` child gives each item a 2-element path `[IntimacyMandyRoot, _field]`
// that resolves to `CParDataModelProperty` (`vtable 0x1461AB1B0`), whose `vtable[+0x98]` (`GetBindingAccess`) returns
// `4` (`READ_WRITE`) from `RVA_PAR_ATTR_BINDING_RW` — whereas a 1-element root `CParDataModelNode + 0x20` hardcodes
// `vtable[+0x98] = 1` (`0x140426320`) and is rejected by `CanLinkProperties` (`0x1422F4600`) for `ObjectDataTemplateConversion`!
const HASH_ROOT_MANDY: u32 = 0x8BDF_708D; // CS_JOAAT("IntimacyMandyRoot")
const HASH_STRUCT_MANDY_CONTACT: u32 = 0xE8D0_F8F0; // CS_JOAAT("IntimacyMandyContact")
const HASH_STRUCT_MANDY_CONV: u32 = 0xD5E4_11C8; // CS_JOAAT("IntimacyMandyConv")
const HASH_STRUCT_MANDY_CHAT: u32 = 0x309E_B483; // CS_JOAAT("IntimacyMandyChat")
const HASH_STRUCT_MANDY_RESP: u32 = 0x0721_90A7; // CS_JOAAT("IntimacyMandyResp0")

const HASH_FIELD_CONTACT: u32 = 0x494A_A4D4; // CS_JOAAT("_contact")
const HASH_FIELD_CONV: u32 = 0x1F11_670F; // CS_JOAAT("_conv")
const HASH_FIELD_CHAT: u32 = 0x421E_53A6; // CS_JOAAT("_chat")
const HASH_FIELD_MSGS: [u32; 4] = [
    0x151E_4021, // CS_JOAAT("_msg0")
    0xC712_240A, // CS_JOAAT("_msg1")
    0xB9D0_0986, // CS_JOAAT("_msg2")
    0xEBA5_ED31, // CS_JOAAT("_msg3")
];
const HASH_FIELD_BODIES: [u32; 4] = [
    0x168F_02A8, // CS_JOAAT("_body0")
    0xEAA9_AAE2, // CS_JOAAT("_body1")
    0x39C6_C917, // CS_JOAAT("_body2")
    0x1435_FDFA, // CS_JOAAT("_body3")
];
const HASH_FIELD_RESP0: u32 = 0x0D3A_0CD6; // CS_JOAAT("_resp0")

const fn joaat_cs_const(s: &str) -> u32 {
    let bytes = s.as_bytes();
    let mut h = 0u32;
    let mut i = 0;
    while i < bytes.len() {
        h = h.wrapping_add(bytes[i] as u32);
        h = h.wrapping_add(h << 10);
        h ^= h >> 6;
        i += 1;
    }
    h = h.wrapping_add(h << 3);
    h ^= h >> 11;
    h = h.wrapping_add(h << 15);
    h
}

pub const STORY_MALE_COUNT: usize = 6;
const HASH_FIELD_STORY_CONTACTS: [u32; STORY_MALE_COUNT] = [
    joaat_cs_const("_storyContact0"),
    joaat_cs_const("_storyContact1"),
    joaat_cs_const("_storyContact2"),
    joaat_cs_const("_storyContact3"),
    joaat_cs_const("_storyContact4"),
    joaat_cs_const("_storyContact5"),
];
const HASH_FIELD_STORY_CONVS: [u32; STORY_MALE_COUNT] = [
    joaat_cs_const("_storyConv0"),
    joaat_cs_const("_storyConv1"),
    joaat_cs_const("_storyConv2"),
    joaat_cs_const("_storyConv3"),
    joaat_cs_const("_storyConv4"),
    joaat_cs_const("_storyConv5"),
];

// Unique `_objectId` / `_uId` identifiers (never collide with stock GTA 6 hashes)
pub const MANDY_OBJ_ID: u32 = 0x4D41_4E44; // "MAND"
pub const STORY_MALE_OBJ_ID_BASE: u32 = 0x4C55_4330; // "LUC0" .. "LUC5"
pub const MANDY_RESP_INVITE_UID: u32 = 0x4D41_5231; // "MAR1"
const MANDY_MSG_UID_BASE: u32 = 0x4D41_4D30; // "MAM0"

// Disjoint custom label hash range for Lucia's 6 story male contacts (`0xBEBE_5500..553F`)
const TXT_STORY_MALE_NAME_BASE: u32 = 0xBEBE_5500; // +0..5
const TXT_STORY_MALE_PREVIEW_BASE: u32 = 0xBEBE_5510; // +0..5

// Verified stock `CONTACT_*` avatars in `ttdb_ui.ttpf` (`mm3_64` seed=0):
const TEX_CONTACT_RAUL: u64 = 0x3FC3_CFB1_629F_4537;
const TEX_CONTACT_BOOBIE: u64 = 0xE02F_129F_C333_E4E6;
const TEX_CONTACT_DREQUAN: u64 = 0x4D3B_B9A7_594A_DA64;
const TEX_CONTACT_BRIAN: u64 = 0x52C5_8681_45F2_89AF;
const TEX_CONTACT_DEFAULT: u64 = 0x5463_2661_C874_78B8;
const TEX_CONTACT_JASON_AVATAR: u64 = 0x5D6B_EE33_AE68_1F21;

// Verified Leonida story male pickup coordinates (`common.rpf@132000`):
const POS_RAULS_HOUSEBOAT: Vec3 = Vec3::new(1304.50, -59.50, 2.40);
const POS_BRIANS_BOATWORKS: Vec3 = Vec3::new(-2519.24, -5888.08, 3.70);
const POS_RUSTY_ANCHOR: Vec3 = Vec3::new(-2246.22, -5274.10, 4.10);

#[derive(Clone, Copy)]
pub struct StoryMaleContact {
    pub display_name: &'static str,
    pub display_name_cstr: &'static CStr,
    pub preview_cstr: &'static CStr,
    pub model_key: u64,
    pub avatar_tex_id: u64,
    pub pickup_pos: Vec3,
    pub pickup_area_name: &'static str,
    pub male_nude_profile: MaleNudeProfile,
    pub chat_opening_cstr: &'static CStr,
    pub chat_resp_cstr: &'static CStr,
    pub chat_lucia_msg_cstr: &'static CStr,
    pub chat_reply_crib_cstr: &'static CStr,
    pub chat_reply_spot_cstr: &'static CStr,
}

impl StoryMaleContact {
    pub const fn name_label_hash(&self, idx: usize) -> u32 {
        TXT_STORY_MALE_NAME_BASE + idx as u32
    }

    pub const fn to_companion_spec(&self, idx: usize) -> crate::bootycall::CompanionSpec {
        crate::bootycall::CompanionSpec {
            display_name: self.display_name,
            model_key: self.model_key,
            outfit_id: None,
            prompt_name_hash: self.name_label_hash(idx),
            pickup_pos: self.pickup_pos,
            pickup_area_name: self.pickup_area_name,
            requires_pipework: false,
            is_mandy_bootycall: false,
            rate_usd: 0,
            nude_profile: FemaleNudeProfile::lucia_default(),
            male_nude_profile: Some(self.male_nude_profile),
        }
    }
}

pub const STORY_MALE_CONTACTS: [StoryMaleContact; STORY_MALE_COUNT] = [
    // [0] Raul Bautista (`cs_raul`, `mr1_lat`, 45 outfits)
    StoryMaleContact {
        display_name: "Raul",
        display_name_cstr: c"Raul Bautista",
        preview_cstr: c"No job tonight, Lucia. Come unwind with me.",
        model_key: 0x0520_920F_DF95_1443,
        avatar_tex_id: TEX_CONTACT_RAUL,
        pickup_pos: POS_RAULS_HOUSEBOAT,
        pickup_area_name: "his houseboat on the bay",
        male_nude_profile: MaleNudeProfile::tan_latino(),
        chat_opening_cstr: c"Lucia. Everything's quiet on the bay tonight — text me if you want to forget the score for a while.",
        chat_resp_cstr: c"Come over to my place, Raul.",
        chat_lucia_msg_cstr: c"Forget business tonight — want to come over to my place?",
        chat_reply_crib_cstr: c"Say no more, chica. Heading straight to your place now.",
        chat_reply_spot_cstr: c"Swing by my houseboat on the bay — I'll be out front.",
    },
    // [1] Boobie Ike (`cs_boobie_ike`, `mr1_afr`, 18 outfits, built-in `0x557E_EA34` genitals)
    StoryMaleContact {
        display_name: "Boobie",
        display_name_cstr: c"Boobie Ike",
        preview_cstr: c"VIP room's open whenever you wanna slide through ;)",
        model_key: 0x1AC3_3233_2A7E_7C3F,
        avatar_tex_id: TEX_CONTACT_BOOBIE,
        pickup_pos: crate::fappages::CLUB_JACK_OF_HEARTS_POS,
        pickup_area_name: "The Jack of Hearts in Crosstown",
        male_nude_profile: MaleNudeProfile::deep_brown(),
        chat_opening_cstr: c"Lucia! Boobie got the club handled tonight — hit me up if you want some real Vice City company.",
        chat_resp_cstr: c"Slide through to my place, Boobie.",
        chat_lucia_msg_cstr: c"Got the night free — wanna come spend it at my place?",
        chat_reply_crib_cstr: c"Say less mama — on my way to your door right now.",
        chat_reply_spot_cstr: c"Pull up outside Jack of Hearts Crosstown — I'll step straight out.",
    },
    // [2] Dre'Quan Priest (`cs_drequan`, `mr1_afr`, 36 outfits)
    StoryMaleContact {
        display_name: "Dre'Quan",
        display_name_cstr: c"Dre'Quan Priest",
        preview_cstr: c"Studio's wrapped — hit me if you're up late.",
        model_key: 0x7BEC_E054_2858_499B,
        avatar_tex_id: TEX_CONTACT_DREQUAN,
        pickup_pos: crate::fappages::CLUB_JACK_OF_HEARTS_POS,
        pickup_area_name: "The Jack of Hearts in Crosstown",
        male_nude_profile: MaleNudeProfile::deep_brown(),
        chat_opening_cstr: c"Yo Lucia, just wrapped at the studio. If you need a break from the madness, text me.",
        chat_resp_cstr: c"Come hang at my place, Dre'Quan.",
        chat_lucia_msg_cstr: c"Definitely need a break — want to come over to mine?",
        chat_reply_crib_cstr: c"Bet. Heading straight over to your crib now ;)",
        chat_reply_spot_cstr: c"Come scoop me outside Jack of Hearts Crosstown.",
    },
    // [3] Brian Heder (`cs_brian_heder`, `mr1_cau`, 20 outfits)
    StoryMaleContact {
        display_name: "Brian",
        display_name_cstr: c"Brian Heder",
        preview_cstr: c"Keys are quiet tonight. Let's have a drink.",
        model_key: 0xB691_2A80_ED6C_91A8,
        avatar_tex_id: TEX_CONTACT_BRIAN,
        pickup_pos: POS_BRIANS_BOATWORKS,
        pickup_area_name: "Brian's Boatworks in Key Lento",
        male_nude_profile: MaleNudeProfile::caucasian(),
        chat_opening_cstr: c"Hey Lucia. Lori's out of town and the boatyard's locked up — text me if you want some company.",
        chat_resp_cstr: c"Come over to my place, Brian.",
        chat_lucia_msg_cstr: c"Sounds good to me — want to come over to my place?",
        chat_reply_crib_cstr: c"Grabbing a bottle and heading right up to your place.",
        chat_reply_spot_cstr: c"Swing by Brian's Boatworks in Key Lento — I'll be out front.",
    },
    // [4] Cal Hampton (`cs_cal`, `mr1_cau`, 45 outfits)
    StoryMaleContact {
        display_name: "Cal",
        display_name_cstr: c"Cal Hampton",
        preview_cstr: c"Off the scanners for once... wanna hang?",
        model_key: 0x78B2_6FDE_4636_0CD8,
        avatar_tex_id: TEX_CONTACT_DEFAULT,
        pickup_pos: POS_RUSTY_ANCHOR,
        pickup_area_name: "The Rusty Anchor in Key Lento",
        male_nude_profile: MaleNudeProfile::caucasian(),
        chat_opening_cstr: c"Hey Lucia, finally stepped away from the radios. If you're bored, hit me up.",
        chat_resp_cstr: c"Come over to my place, Cal.",
        chat_lucia_msg_cstr: c"I could use the company — wanna come over to my place?",
        chat_reply_crib_cstr: c"Whoa, seriously? I'm already on my way over!",
        chat_reply_spot_cstr: c"I'm outside The Rusty Anchor in Key Lento — pick me up!",
    },
    // [5] Jason Duval (`player_story000_01`, `mr1_cau`, native `0x7D49_E472` genitals)
    StoryMaleContact {
        display_name: "Jason",
        display_name_cstr: c"Jason",
        preview_cstr: c"Miss you already babe. Text me when you're free ;)",
        model_key: JASON_MODEL_KEY,
        avatar_tex_id: TEX_CONTACT_JASON_AVATAR,
        pickup_pos: POS_RUSTY_ANCHOR,
        pickup_area_name: "The Rusty Anchor in Key Lento",
        male_nude_profile: MaleNudeProfile::jason_native(),
        chat_opening_cstr: c"Hey babe, been thinking about you all day. Text me whenever you want me all to yourself ;)",
        chat_resp_cstr: c"Get over here, Jason ;)",
        chat_lucia_msg_cstr: c"Stop talking and get over to my place right now ;)",
        chat_reply_crib_cstr: c"Heading straight to your door right now babe ;)",
        chat_reply_spot_cstr: c"Come pick me up outside The Rusty Anchor — I'm waiting.",
    },
];

#[inline]
fn story_male_index_from_obj_id(obj_id: u32) -> Option<usize> {
    if obj_id >= STORY_MALE_OBJ_ID_BASE && obj_id < STORY_MALE_OBJ_ID_BASE + STORY_MALE_COUNT as u32 {
        Some((obj_id - STORY_MALE_OBJ_ID_BASE) as usize)
    } else {
        None
    }
}

// `UIScriptEventMgr` channels, engine `ev[0]` event types (`0x142A52A70`), and RBF0 `ev[2]` HashParameters
const CHANNEL_CELLPHONE_CI: u32 = 0xC44A_10D7;
const CHANNEL_CELLPHONE_CS: u32 = 0xF8B7_61CE;

// Verified engine `UIScriptEvent.event_hash` (`ev[0]`) values from `0x142A52A70` & `0x14233A700`:
const EV_TYPE_ITEM_FOCUSED: u32 = 0x9847_50E7;
const EV_TYPE_ITEM_UNFOCUSED: u32 = 0xDA4D_50F6;
const EV_TYPE_ITEM_SELECTED: u32 = 0xB841_988C;
#[allow(dead_code)]
const EV_TYPE_HOTKEY: u32 = 0x4A86_5EDE;

// Verified RBF0 `ScriptEventOp.HashParameter` (`ev[2]`) values (match both CI & CS variants):
const EV_ACCEPT_CI: u32 = 0x5DAF_DC72;
const EV_ACCEPT_CS: u32 = 0xA67A_ED64;
const EV_OPEN_WHATUP_CI: u32 = 0x8FCC_FF07;
const EV_OPEN_WHATUP_CS: u32 = 0xBC08_B0B4;
const EV_CALL_CI: u32 = 0x6273_D2ED;
const EV_CALL_CS: u32 = 0xE3ED_334C;
const EV_EXIT_CI: u32 = 0x728E_4B44;
const EV_EXIT_CS: u32 = 0xBF6F_79CF;
const EV_TEMP_EXIT_CI: u32 = 0xDE4D_21CB;
const EV_TEMP_EXIT_CS: u32 = 0x15CA_731E;

// Cellphone UIApp transitions (`data.rpf` `phone_launcher` & `app_text_messenger`)
const TRANS_TO_APP_CONTACTS: u32 = 0x5A77_E648;
const TRANS_TO_APP_TEXT_MESSENGER: u32 = 0xAEBD_6A85;
const TRANS_TO_TEXT_MESSENGER_MAIN: u32 = 0x696A_83F2;
const TRANS_TO_TEXT_MESSENGER_CHATROOM: u32 = 0x8893_0F92;
const TRANS_EXIT_APP: u32 = 0xF3D4_D121;

// Disjoint custom label hashes served via `bbc_mods::pause_entries::set_label` (`native_ui.rs` uses `0xBEBE_5000..5004`)
const TXT_PREVIEW_IDLE: u32 = 0xBEBE_5100;
const TXT_PREVIEW_INVITED: u32 = 0xBEBE_5101;
const TXT_MSG_OPENING: u32 = 0xBEBE_5102;
const TXT_RESP_INVITE: u32 = 0xBEBE_5103;
const TXT_MSG_JASON_INVITE: u32 = 0xBEBE_5104;
const TXT_MSG_MANDY_REPLY: u32 = 0xBEBE_5105;
const TXT_MSG_TYPING_STATUS: u32 = 0xBEBE_5106;
const TXT_RESP_INVITE_AGAIN: u32 = 0xBEBE_5107;
const TXT_PREVIEW_FOLLOWUP: u32 = 0xBEBE_5108;
const TXT_MSG_FOLLOWUP: u32 = 0xBEBE_5109;
const TXT_PROMPT_SEND: u32 = 0xBEBE_510A;
const TXT_PROMPT_BACK: u32 = 0xBEBE_510B;

// Disjoint dynamic label hashes for Fappages escort WhatUp! booking chat (`0xBEBE_5360..5364`)
const TXT_ESCORT_OPENING: u32 = 0xBEBE_5360;
const TXT_ESCORT_RESP: u32 = 0xBEBE_5361;
const TXT_ESCORT_JASON_MSG: u32 = 0xBEBE_5362;
const TXT_ESCORT_REPLY: u32 = 0xBEBE_5363;
const TXT_ESCORT_RESP_AGAIN: u32 = 0xBEBE_5364;
const RAW_ESCORT_JASON_MSG: &CStr = c"Saw your Fappages ad — I'm ready to book tonight.";
const RAW_ESCORT_RESP_AGAIN: &CStr = c"Book again / head over?";
const RAW_PESTER_JASON_MSG: &CStr = c"Hey! Saw we matched on Pester — let's link up!";
const RAW_PESTER_RESP_AGAIN: &CStr = c"Still down to hang out?";
const PESTER_CHAT_OFFSET: i32 = 1000;
const STORY_MALE_CHAT_OFFSET: i32 = 2000;

struct ActivePartnerInfo {
    display_name: &'static str,
    name_label_hash: u32,
    portrait_tex_id: u64,
    chat_opening_cstr: &'static CStr,
    chat_resp_cstr: &'static CStr,
    chat_jason_cstr: &'static CStr,
    chat_reply_crib_cstr: &'static CStr,
    chat_reply_spot_cstr: &'static CStr,
    chat_resp_again_cstr: &'static CStr,
    companion_spec: crate::bootycall::CompanionSpec,
}

fn active_partner_info(slot_idx: i32) -> Option<ActivePartnerInfo> {
    if slot_idx >= STORY_MALE_CHAT_OFFSET && ((slot_idx - STORY_MALE_CHAT_OFFSET) as usize) < STORY_MALE_COUNT {
        let idx = (slot_idx - STORY_MALE_CHAT_OFFSET) as usize;
        let sm = &STORY_MALE_CONTACTS[idx];
        return Some(ActivePartnerInfo {
            display_name: sm.display_name,
            name_label_hash: sm.name_label_hash(idx),
            portrait_tex_id: sm.avatar_tex_id,
            chat_opening_cstr: sm.chat_opening_cstr,
            chat_resp_cstr: sm.chat_resp_cstr,
            chat_jason_cstr: sm.chat_lucia_msg_cstr,
            chat_reply_crib_cstr: sm.chat_reply_crib_cstr,
            chat_reply_spot_cstr: sm.chat_reply_spot_cstr,
            chat_resp_again_cstr: RAW_RESP_INVITE_AGAIN,
            companion_spec: sm.to_companion_spec(idx),
        });
    }
    if slot_idx >= 0 && (slot_idx as usize) < crate::fappages::AD_COUNT {
        let idx = slot_idx as usize;
        let ad = &crate::fappages::active_ads()[idx];
        return Some(ActivePartnerInfo {
            display_name: ad.display_name,
            name_label_hash: ad.name_label_hash(idx),
            portrait_tex_id: ad.portrait_tex_id,
            chat_opening_cstr: ad.chat_opening_cstr,
            chat_resp_cstr: ad.chat_resp_cstr,
            chat_jason_cstr: RAW_ESCORT_JASON_MSG,
            chat_reply_crib_cstr: ad.chat_reply_crib_cstr,
            chat_reply_spot_cstr: ad.chat_reply_club_cstr,
            chat_resp_again_cstr: RAW_ESCORT_RESP_AGAIN,
            companion_spec: crate::fappages::active_ad_to_companion_spec(idx),
        });
    }
    let pester_list = crate::pester::active_profiles();
    if slot_idx >= PESTER_CHAT_OFFSET && ((slot_idx - PESTER_CHAT_OFFSET) as usize) < pester_list.len() {
        let idx = (slot_idx - PESTER_CHAT_OFFSET) as usize;
        let p = &pester_list[idx];
        return Some(ActivePartnerInfo {
            display_name: p.display_name,
            name_label_hash: p.name_label_hash(idx),
            portrait_tex_id: p.portrait_tex_id,
            chat_opening_cstr: p.chat_opening_cstr,
            chat_resp_cstr: p.chat_resp_cstr,
            chat_jason_cstr: RAW_PESTER_JASON_MSG,
            chat_reply_crib_cstr: p.chat_reply_crib_cstr,
            chat_reply_spot_cstr: p.chat_reply_spot_cstr,
            chat_resp_again_cstr: RAW_PESTER_RESP_AGAIN,
            companion_spec: crate::pester::active_profile_to_companion_spec(idx),
        });
    }
    None
}

// `rage::parMember` ABI constants verified in `game_scarlett_master.exe` & `sixm-client/src/phone_ui.rs`
const PAR_TYPE_BOOL: u8 = 0x00;
const PAR_TYPE_INT32: u8 = 0x05;
const PAR_TYPE_STRING: u8 = 0x0B;
const PAR_TYPE_STRUCT: u8 = 0x0C;
const PAR_STR_SUBTYPE_POINTER: u8 = 0x01;
const PAR_STR_SUBTYPE_HASH32: u8 = 0x07;
const PAR_STR_SUBTYPE_HASH64: u8 = 0x0E;
const PAR_STRUCT_SUBTYPE_EMBEDDED: u8 = 0x00;

const RAW_NAME_MANDY: &CStr = c"Mandy";
const RAW_PREVIEW_IDLE: &CStr = c"Text me anytime you want some company ;)";
const RAW_PREVIEW_INVITED: &CStr = c"Hell yes. Come pick me up ;)";
const RAW_MSG_OPENING: &CStr = c"Hey Jason, thanks again for fixing my sink. Text me anytime you want some company ;)";
const RAW_RESP_INVITE: &CStr = c"Want to come over to my place?";
const RAW_MSG_JASON_INVITE: &CStr = c"Want to come over to my place?";
const RAW_MSG_MANDY_REPLY: &CStr = c"Hell yes. Come pick me up, or I'll head right over ;)";
const RAW_MSG_TYPING: &CStr = c"Mandy is typing...";
const RAW_RESP_INVITE_AGAIN: &CStr = c"Still down to come over?";
const RAW_PREVIEW_FOLLOWUP: &CStr = c"That was amazing... text me anytime for round two ;)";
const RAW_MSG_FOLLOWUP: &CStr = c"That was amazing, Jason... text me anytime you want round two ;)";

/// Conversation progression state for Mandy's WhatUp! thread.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatState {
    /// Opening message from Mandy + selectable native `"Want to come over to my place?"` response bubble.
    ReadyToInvite = 0,
    /// Jason sent his text; Mandy is typing for ~1.5 s.
    MandyTyping = 1,
    /// Mandy replied with `Text_Alert` chime and accepted the bootycall invite.
    InviteAccepted = 2,
}

impl ChatState {
    fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::MandyTyping,
            2 => Self::InviteAccepted,
            _ => Self::ReadyToInvite,
        }
    }
}

// --- Runtime state ---
static BOOTYCALL_ENABLED: AtomicBool = AtomicBool::new(true);
static UNLOCKED_CACHED: AtomicBool = AtomicBool::new(false);
static LUCIA_UNLOCKED_CACHED: AtomicBool = AtomicBool::new(false);
static LAST_PIPEWORK_DONE: AtomicBool = AtomicBool::new(false);
static LAST_UNLOCK_POLL_MS: AtomicU64 = AtomicU64::new(0);
static LAST_GATE_SIG: AtomicU64 = AtomicU64::new(u64::MAX);
static LAST_CELLPHONE_ACTIVE: AtomicBool = AtomicBool::new(false);
static LAST_MISSION_PROBE: Mutex<Option<MissionProbeSnapshot>> = Mutex::new(None);
static LOGGED_PHONE_REFRESHES: AtomicU32 = AtomicU32::new(0);
static LOGGED_OBJ_TEMPLATE_REFRESHES: AtomicU32 = AtomicU32::new(0);
static LOGGED_REG_FAIL: AtomicBool = AtomicBool::new(false);

static REGISTERED: AtomicBool = AtomicBool::new(false);
static REGISTERING: AtomicBool = AtomicBool::new(false);

static MANDY_CHAT_OPEN: AtomicBool = AtomicBool::new(false);
/// `-1` = Mandy's stock Bootycall chatroom; `0..AD_COUNT` = Fappages escort WhatUp! booking chatroom.
static ACTIVE_ESCORT_IDX: AtomicI32 = AtomicI32::new(-1);
static MANDY_AVATAR_TEX_ID: AtomicU64 = AtomicU64::new(0);
static PENDING_COMPANION_INVITE: Mutex<Option<crate::bootycall::CompanionSpec>> = Mutex::new(None);
static IN_CONTACTS_SCREEN: AtomicBool = AtomicBool::new(false);
static ENTERED_CHAT_FROM_CONTACTS: AtomicBool = AtomicBool::new(false);
static LAST_FOCUSED_OBJ_ID: AtomicU32 = AtomicU32::new(0);
static CHAT_STATE: AtomicU8 = AtomicU8::new(ChatState::ReadyToInvite as u8);
static TYPING_DONE_AT_MS: AtomicU64 = AtomicU64::new(0);
/// Escort index latched when `SendMandyInvite` begins the 1.5 s typing timer so backing out of
/// WhatUp! mid-typing still dispatches the texted escort rather than falling back to Mandy.
static TYPING_ESCORT_IDX: AtomicI32 = AtomicI32::new(-1);
static PENDING_TRANSITION_AT_MS: AtomicU64 = AtomicU64::new(0);
static PENDING_TRANSITION_HASH: AtomicU32 = AtomicU32::new(0);
/// Second queued transition step (used for 3-step `app_news -> exit_app -> to_app_text_messenger -> to_text_messenger_chatroom`).
static PENDING_TRANSITION2_HASH: AtomicU32 = AtomicU32::new(0);
static PENDING_CHAT_REFRESH: AtomicBool = AtomicBool::new(false);
static BOOTYCALL_INVITE_PENDING: AtomicBool = AtomicBool::new(false);
static LOGGED_PHONE_EVENTS: AtomicU32 = AtomicU32::new(0);
static LOGGED_CHAT_REDIRECTS: AtomicU32 = AtomicU32::new(0);

thread_local! {
    static IN_REFRESH_HOOK: Cell<bool> = const { Cell::new(false) };
    static IN_BODY_HOOK: Cell<bool> = const { Cell::new(false) };
    static IN_EVENT_HOOK: Cell<bool> = const { Cell::new(false) };
}

pub fn enabled() -> bool {
    BOOTYCALL_ENABLED.load(Ordering::Relaxed)
}

pub fn is_bootycall_enabled() -> bool {
    enabled()
}

pub fn set_enabled(on: bool) {
    BOOTYCALL_ENABLED.store(on, Ordering::Relaxed);
    crate::fappages::set_enabled(on);
    crate::pester::set_enabled(on);
    if !on {
        MANDY_CHAT_OPEN.store(false, Ordering::Release);
        UNLOCKED_CACHED.store(false, Ordering::Release);
        crate::bootycall::request_abort();
    }
}

/// Returns true if Mandy has accepted a WhatUp! bootycall invite and is waiting to be picked up / spawned.
#[allow(dead_code)]
pub fn take_invite_accepted() -> bool {
    BOOTYCALL_INVITE_PENDING.swap(false, Ordering::AcqRel)
}

/// Returns the next accepted companion invite (`CompanionSpec::mandy()` or a booked Fappages stripper).
pub fn take_companion_invite_accepted() -> Option<crate::bootycall::CompanionSpec> {
    if let Ok(mut slot) = PENDING_COMPANION_INVITE.lock() {
        if let Some(spec) = slot.take() {
            BOOTYCALL_INVITE_PENDING.store(false, Ordering::Release);
            return Some(spec);
        }
    }
    if BOOTYCALL_INVITE_PENDING.swap(false, Ordering::AcqRel) {
        return Some(crate::bootycall::CompanionSpec::mandy());
    }
    None
}

#[inline]
fn is_escort_chat_active() -> bool {
    let idx = ACTIVE_ESCORT_IDX.load(Ordering::Acquire);
    if idx >= STORY_MALE_CHAT_OFFSET {
        ((idx - STORY_MALE_CHAT_OFFSET) as usize) < STORY_MALE_COUNT && should_expose_lucia_contacts()
    } else if idx >= PESTER_CHAT_OFFSET {
        ((idx - PESTER_CHAT_OFFSET) as usize) < crate::pester::active_profiles().len()
            && crate::pester::should_expose_pester()
    } else if idx >= 0 {
        (idx as usize) < crate::fappages::AD_COUNT && crate::fappages::should_expose_fappages()
    } else {
        false
    }
}

/// Restores Mandy's stock header/avatar/sender fields in `ROOT_DATA` after an escort booking chat closes.
fn restore_mandy_chat_identity() {
    let mandy_tex = MANDY_AVATAR_TEX_ID.load(Ordering::Acquire);
    unsafe {
        let root = &mut *ROOT_DATA.get();
        root.chat.header_label = HASH_LABEL_MANDY;
        if mandy_tex != 0 {
            root.chat.icon_tex_id = mandy_tex;
            for m in root.msgs.iter_mut() {
                m.sender_tex_id = mandy_tex;
            }
        }
        for m in root.msgs.iter_mut() {
            m.sender_name = HASH_LABEL_MANDY;
        }
    }
}

/// Opens a live native WhatUp! chatroom for a Fappages stripper (`ad_idx`) so Jason can book her
/// via classic Backpage "Text to Book" flow (reusing VISF's live-verified WhatUp! chatroom engine).
pub fn open_escort_booking_chat(ad_idx: usize) {
    let idx = ad_idx.min(crate::fappages::AD_COUNT - 1);
    let ad = &crate::fappages::active_ads()[idx];
    let name_hash = ad.name_label_hash(idx);
    let near_crib = local_player_ped()
        .and_then(crate::rva::entity_world_pos)
        .is_some_and(|p| crate::bootycall::select_spawn_mode_live(p) == crate::bootycall::SpawnMode::WalkUpAtJasonsCrib);
    let reply_cstr = if near_crib { ad.chat_reply_crib_cstr } else { ad.chat_reply_club_cstr };

    bbc_mods::pause_entries::set_label(TXT_ESCORT_OPENING, Some(ad.chat_opening_cstr));
    bbc_mods::pause_entries::set_label(TXT_ESCORT_RESP, Some(ad.chat_resp_cstr));
    bbc_mods::pause_entries::set_label(TXT_ESCORT_JASON_MSG, Some(RAW_ESCORT_JASON_MSG));
    bbc_mods::pause_entries::set_label(TXT_ESCORT_REPLY, Some(reply_cstr));
    bbc_mods::pause_entries::set_label(TXT_ESCORT_RESP_AGAIN, Some(RAW_ESCORT_RESP_AGAIN));

    ACTIVE_ESCORT_IDX.store(idx as i32, Ordering::Release);
    CHAT_STATE.store(ChatState::ReadyToInvite as u8, Ordering::Release);
    TYPING_DONE_AT_MS.store(0, Ordering::Release);
    ENTERED_CHAT_FROM_CONTACTS.store(false, Ordering::Release);
    MANDY_CHAT_OPEN.store(true, Ordering::Release);
    LAST_FOCUSED_OBJ_ID.store(MANDY_RESP_INVITE_UID, Ordering::Release);

    unsafe {
        let root = &mut *ROOT_DATA.get();
        root.chat.header_label = name_hash;
        root.chat.icon_tex_id = ad.portrait_tex_id;
        root.chat.group_member_count = 0;
        root.chat.conversation_view_is_typing = 0;
        root.chat.accept_prompt_label = TXT_PROMPT_SEND;
        root.chat.accept_prompt_visibility = 1;
        root.chat.back_prompt_label = TXT_PROMPT_BACK;
        root.chat.enable_inputs = 1;
        for m in root.msgs.iter_mut() {
            m.sender_name = name_hash;
            m.sender_tex_id = ad.portrait_tex_id;
        }
    }

    // Verified in `phone_launcher` (`9645f8a2a96c09f2.zmt`): `app_news` only links `exit_app` back
    // to `app_homescreen_view`, so hop cleanly: `exit_app` -> `to_app_text_messenger` -> `to_text_messenger_chatroom`!
    let ok = request_cellphone_transition(TRANS_EXIT_APP);
    PENDING_TRANSITION_AT_MS.store(crate::now_ms().saturating_add(220), Ordering::Release);
    PENDING_TRANSITION_HASH.store(TRANS_TO_APP_TEXT_MESSENGER, Ordering::Release);
    PENDING_TRANSITION2_HASH.store(TRANS_TO_TEXT_MESSENGER_CHATROOM, Ordering::Release);
    tracing::info!(
        "intimacy/phone: opened Fappages WhatUp! booking chat for '{}' (idx={idx}, near_crib={near_crib}, exit_news_ok={ok})",
        ad.display_name
    );
}

/// Opens a live native WhatUp! chatroom for a matched Pester date (`profile_idx`, free meetup!).
pub fn open_pester_match_chat(profile_idx: usize) {
    let list = crate::pester::active_profiles();
    let idx = profile_idx.min(list.len() - 1);
    let p = &list[idx];
    let name_hash = p.name_label_hash(idx);
    let near_crib = local_player_ped()
        .and_then(crate::rva::entity_world_pos)
        .is_some_and(|pos| crate::bootycall::select_spawn_mode_live(pos) == crate::bootycall::SpawnMode::WalkUpAtJasonsCrib);
    let reply_cstr = if near_crib { p.chat_reply_crib_cstr } else { p.chat_reply_spot_cstr };

    bbc_mods::pause_entries::set_label(TXT_ESCORT_OPENING, Some(p.chat_opening_cstr));
    bbc_mods::pause_entries::set_label(TXT_ESCORT_RESP, Some(p.chat_resp_cstr));
    bbc_mods::pause_entries::set_label(TXT_ESCORT_JASON_MSG, Some(RAW_PESTER_JASON_MSG));
    bbc_mods::pause_entries::set_label(TXT_ESCORT_REPLY, Some(reply_cstr));
    bbc_mods::pause_entries::set_label(TXT_ESCORT_RESP_AGAIN, Some(RAW_PESTER_RESP_AGAIN));

    ACTIVE_ESCORT_IDX.store(PESTER_CHAT_OFFSET + idx as i32, Ordering::Release);
    CHAT_STATE.store(ChatState::ReadyToInvite as u8, Ordering::Release);
    TYPING_DONE_AT_MS.store(0, Ordering::Release);
    ENTERED_CHAT_FROM_CONTACTS.store(false, Ordering::Release);
    MANDY_CHAT_OPEN.store(true, Ordering::Release);
    LAST_FOCUSED_OBJ_ID.store(MANDY_RESP_INVITE_UID, Ordering::Release);

    unsafe {
        let root = &mut *ROOT_DATA.get();
        root.chat.header_label = name_hash;
        root.chat.icon_tex_id = p.portrait_tex_id;
        root.chat.group_member_count = 0;
        root.chat.conversation_view_is_typing = 0;
        root.chat.accept_prompt_label = TXT_PROMPT_SEND;
        root.chat.accept_prompt_visibility = 1;
        root.chat.back_prompt_label = TXT_PROMPT_BACK;
        root.chat.enable_inputs = 1;
        for m in root.msgs.iter_mut() {
            m.sender_name = name_hash;
            m.sender_tex_id = p.portrait_tex_id;
        }
    }

    // Verified in `phone_launcher` (`9645f8a2a96c09f2.zmt`): `app_dating` links `exit_app` back
    // to `app_homescreen_view`, so hop cleanly: `exit_app` -> `to_app_text_messenger` -> `to_text_messenger_chatroom`!
    let ok = request_cellphone_transition(TRANS_EXIT_APP);
    PENDING_TRANSITION_AT_MS.store(crate::now_ms().saturating_add(220), Ordering::Release);
    PENDING_TRANSITION_HASH.store(TRANS_TO_APP_TEXT_MESSENGER, Ordering::Release);
    PENDING_TRANSITION2_HASH.store(TRANS_TO_TEXT_MESSENGER_CHATROOM, Ordering::Release);
    tracing::info!(
        "intimacy/phone: opened Pester WhatUp! chat for '{}' (idx={idx}, near_crib={near_crib}, exit_dating_ok={ok})",
        p.display_name
    );
}

/// Opens a live native WhatUp! chatroom for one of Lucia's 6 story male contacts.
fn open_story_male_chat(story_idx: usize, from_contacts: bool) {
    let idx = story_idx.min(STORY_MALE_COUNT - 1);
    let sm = &STORY_MALE_CONTACTS[idx];
    let name_hash = sm.name_label_hash(idx);
    let near_crib = local_player_ped()
        .and_then(crate::rva::entity_world_pos)
        .is_some_and(|pos| crate::bootycall::select_spawn_mode_live(pos) == crate::bootycall::SpawnMode::WalkUpAtJasonsCrib);
    let reply_cstr = if near_crib { sm.chat_reply_crib_cstr } else { sm.chat_reply_spot_cstr };

    bbc_mods::pause_entries::set_label(TXT_ESCORT_OPENING, Some(sm.chat_opening_cstr));
    bbc_mods::pause_entries::set_label(TXT_ESCORT_RESP, Some(sm.chat_resp_cstr));
    bbc_mods::pause_entries::set_label(TXT_ESCORT_JASON_MSG, Some(sm.chat_lucia_msg_cstr));
    bbc_mods::pause_entries::set_label(TXT_ESCORT_REPLY, Some(reply_cstr));
    bbc_mods::pause_entries::set_label(TXT_ESCORT_RESP_AGAIN, Some(RAW_RESP_INVITE_AGAIN));

    ACTIVE_ESCORT_IDX.store(STORY_MALE_CHAT_OFFSET + idx as i32, Ordering::Release);
    CHAT_STATE.store(ChatState::ReadyToInvite as u8, Ordering::Release);
    TYPING_DONE_AT_MS.store(0, Ordering::Release);
    ENTERED_CHAT_FROM_CONTACTS.store(from_contacts, Ordering::Release);
    MANDY_CHAT_OPEN.store(true, Ordering::Release);
    LAST_FOCUSED_OBJ_ID.store(MANDY_RESP_INVITE_UID, Ordering::Release);

    unsafe {
        let root = &mut *ROOT_DATA.get();
        root.story_contacts[idx].new_contact_visible = 0;
        root.story_convs[idx].has_unread = 0;
        root.chat.header_label = name_hash;
        root.chat.icon_tex_id = sm.avatar_tex_id;
        root.chat.group_member_count = 0;
        root.chat.conversation_view_is_typing = 0;
        root.chat.accept_prompt_label = TXT_PROMPT_SEND;
        root.chat.accept_prompt_visibility = 1;
        root.chat.back_prompt_label = TXT_PROMPT_BACK;
        root.chat.enable_inputs = 1;
        for m in root.msgs.iter_mut() {
            m.sender_name = name_hash;
            m.sender_tex_id = sm.avatar_tex_id;
        }
    }
    sync_chat_header_props(false, true);
    if from_contacts {
        let ok = request_cellphone_transition(TRANS_TO_APP_TEXT_MESSENGER);
        PENDING_TRANSITION_AT_MS.store(crate::now_ms().saturating_add(160), Ordering::Release);
        PENDING_TRANSITION_HASH.store(TRANS_TO_TEXT_MESSENGER_CHATROOM, Ordering::Release);
        tracing::info!(
            "intimacy/phone: Lucia selected story contact '{}' in Contacts -> transitioning to WhatUp! chatroom (step1_ok={ok})",
            sm.display_name
        );
    } else {
        let ok = request_cellphone_transition(TRANS_TO_TEXT_MESSENGER_CHATROOM);
        tracing::info!(
            "intimacy/phone: Lucia selected story contact '{}' in WhatUp! -> opening native chatroom (ok={ok})",
            sm.display_name
        );
    }
}

/// Called after a safehouse hangout scene with a Fappages escort finishes cleanly.
pub fn on_escort_hangout_completed() {
    play_text_alert_sound();
    tracing::info!("intimacy/phone: Fappages escort hangout completed cleanly");
}

/// Called after a safehouse hangout scene with Mandy finishes cleanly: drops a follow-up WhatUp!
/// text with GTA 6's native `Text_Alert` chime and resets the chat so Jason can text her again anytime.
pub fn on_hangout_completed() {
    if !enabled() || !crate::is_enabled() {
        return;
    }
    CHAT_STATE.store(ChatState::ReadyToInvite as u8, Ordering::Release);
    TYPING_DONE_AT_MS.store(0, Ordering::Release);
    unsafe {
        let root = &mut *ROOT_DATA.get();
        root.conv.body_label = TXT_PREVIEW_FOLLOWUP;
        root.conv.body_raw_text = RAW_PREVIEW_FOLLOWUP.as_ptr();
        root.conv.has_unread = 1;
        root.bodies[0].primary_text = TXT_MSG_FOLLOWUP;
        root.bodies[0].primary_raw_text = RAW_MSG_FOLLOWUP.as_ptr();
        root.bodies[2].primary_text = TXT_MSG_TYPING_STATUS;
        root.bodies[2].primary_raw_text = RAW_MSG_TYPING.as_ptr();
        root.resp0.response_text = TXT_RESP_INVITE;
        root.resp0.response_raw_text = RAW_RESP_INVITE.as_ptr();
    }
    play_text_alert_sound();
    notify_datamodel_property(&[HASH_ROOT_MANDY, HASH_FIELD_CONV, HASH_BODY_LABEL]);
    notify_datamodel_property(&[HASH_ROOT_MANDY, HASH_FIELD_CONV, HASH_BODY_RAW_TEXT]);
    notify_datamodel_property(&[HASH_ROOT_MANDY, HASH_FIELD_BODIES[0], HASH_PRIMARY_TEXT]);
    notify_datamodel_property(&[HASH_ROOT_MANDY, HASH_FIELD_BODIES[0], HASH_PRIMARY_RAW_TEXT]);
    tracing::info!("intimacy/phone: posted Mandy post-hangout WhatUp! follow-up text & reset chat state");
}

/// Resets Mandy's WhatUp! chat state back to fresh post-Pipework defaults when loading a
/// pre-Pipework save so messages/timers from another save never bleed across save loads.
fn reset_chat_for_save_switch() {
    CHAT_STATE.store(ChatState::ReadyToInvite as u8, Ordering::Release);
    TYPING_DONE_AT_MS.store(0, Ordering::Release);
    BOOTYCALL_INVITE_PENDING.store(false, Ordering::Release);
    MANDY_CHAT_OPEN.store(false, Ordering::Release);
    ENTERED_CHAT_FROM_CONTACTS.store(false, Ordering::Release);
    LAST_FOCUSED_OBJ_ID.store(0, Ordering::Release);
    PENDING_TRANSITION_HASH.store(0, Ordering::Release);
    PENDING_TRANSITION2_HASH.store(0, Ordering::Release);
    PENDING_CHAT_REFRESH.store(false, Ordering::Release);
    unsafe {
        let root = &mut *ROOT_DATA.get();
        root.conv.body_label = TXT_PREVIEW_IDLE;
        root.conv.body_raw_text = RAW_PREVIEW_IDLE.as_ptr();
        root.conv.has_unread = 0;
        root.bodies[0].primary_text = TXT_MSG_OPENING;
        root.bodies[0].primary_raw_text = RAW_MSG_OPENING.as_ptr();
        root.bodies[2].primary_text = TXT_MSG_TYPING_STATUS;
        root.bodies[2].primary_raw_text = RAW_MSG_TYPING.as_ptr();
        root.resp0.response_text = TXT_RESP_INVITE;
        root.resp0.response_raw_text = RAW_RESP_INVITE.as_ptr();
    }
}

#[inline]
fn should_expose_mandy() -> bool {
    enabled() && crate::is_enabled() && UNLOCKED_CACHED.load(Ordering::Acquire)
}

#[inline]
fn should_expose_lucia_contacts() -> bool {
    enabled() && crate::is_enabled() && LUCIA_UNLOCKED_CACHED.load(Ordering::Acquire)
}

/// Registers all native WhatUp! / Contacts text labels via `bbc_mods::pause_entries::set_label`.
pub fn register_labels() {
    bbc_mods::pause_entries::set_label(TXT_PREVIEW_IDLE, Some(c"Text me anytime you want some company ;)"));
    bbc_mods::pause_entries::set_label(TXT_PREVIEW_INVITED, Some(c"Hell yes. Come pick me up ;)"));
    bbc_mods::pause_entries::set_label(TXT_MSG_OPENING, Some(RAW_MSG_OPENING));
    bbc_mods::pause_entries::set_label(TXT_RESP_INVITE, Some(RAW_RESP_INVITE));
    bbc_mods::pause_entries::set_label(TXT_MSG_JASON_INVITE, Some(RAW_MSG_JASON_INVITE));
    bbc_mods::pause_entries::set_label(TXT_MSG_MANDY_REPLY, Some(RAW_MSG_MANDY_REPLY));
    bbc_mods::pause_entries::set_label(TXT_MSG_TYPING_STATUS, Some(RAW_MSG_TYPING));
    bbc_mods::pause_entries::set_label(TXT_RESP_INVITE_AGAIN, Some(RAW_RESP_INVITE_AGAIN));
    bbc_mods::pause_entries::set_label(TXT_PREVIEW_FOLLOWUP, Some(RAW_PREVIEW_FOLLOWUP));
    bbc_mods::pause_entries::set_label(TXT_MSG_FOLLOWUP, Some(RAW_MSG_FOLLOWUP));
    bbc_mods::pause_entries::set_label(TXT_PROMPT_SEND, Some(c"Send"));
    bbc_mods::pause_entries::set_label(TXT_PROMPT_BACK, Some(c"Back"));
    for (i, sm) in STORY_MALE_CONTACTS.iter().enumerate() {
        bbc_mods::pause_entries::set_label(TXT_STORY_MALE_NAME_BASE + i as u32, Some(sm.display_name_cstr));
        bbc_mods::pause_entries::set_label(TXT_STORY_MALE_PREVIEW_BASE + i as u32, Some(sm.preview_cstr));
    }
}

// =================================================================================================
// Native `rage::parStructure` + `CParDataModelNode` ABI definitions (100% byte-verified against 1.0.2.1)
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

/// `rage::parMemberStruct::Data` (`par_type = 0x0C`, 64 bytes), byte-verified against `0x14685F607`,
/// `0x145055C80`, and `0x144E699B0` (`mov rax, [rcx + 0x24]` -> `structure_ptr`).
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

/// `atFixedArray<u32, 48>` DataModel path buffer (`IUIDataModelNode::GetPath` & `fwuiPathDataContext`).
#[repr(C, align(8))]
struct UiDataModelPathBuf {
    span_ptr: usize,
    span_len: usize,
    hashes: [u32; 48],
    count: i32,
    _pad: i32,
}

impl UiDataModelPathBuf {
    fn empty() -> Self {
        Self {
            span_ptr: 0,
            span_len: 0,
            hashes: [0u32; 48],
            count: 0,
            _pad: 0,
        }
    }

    fn pair(root_hash: u32, field_hash: u32) -> Self {
        let mut s = Self::empty();
        s.hashes[0] = root_hash;
        s.hashes[1] = field_hash;
        s.count = 2;
        s.span_len = 2;
        s
    }

    #[inline]
    fn fix_span_ptr(&mut self) {
        self.span_ptr = self.hashes.as_ptr() as usize;
        self.span_len = (self.count.max(0) as usize).min(48);
    }
}

/// Stack-constructible `fwuiPathDataContext` (`0xE8` bytes, vtable `0x146318D70`), cloned synchronously
/// by `widget::SetDataContext` (`0x14105B8C0 -> 0x14105BBE0`) inside `CreateAndInsertUIItem` (`0x141998390`).
#[repr(C, align(8))]
struct PathDataContext {
    vtable: usize,
    refcount: i32,
    _pad: i32,
    path: UiDataModelPathBuf,
}

/// Minimal item descriptor expected by `CreateAndInsertUIItem` (`0x141998390 -> 0x1419983F0 -> 0x141998470`):
/// reads ONLY `[+0x18]` (`data_context`), `[+0x20]` (`template_hash`), and `[+0x28]` (`is_selected`).
#[repr(C, align(8))]
struct UiItemDesc {
    _unused: [usize; 3],
    data_context: usize,
    template_hash: u32,
    _pad: u32,
    is_selected: u8,
    _pad2: [u8; 7],
}

/// Exact 24-byte `UIScriptEvent` passed to `UIScriptEventMgr::PushEvent` (`0x141B96760`), verified via
/// `0x141B96570`, `0x144035020`, `0x1411CF120`, and `0x144035030`.
#[repr(C)]
#[derive(Copy, Clone, Debug)]
struct UiScriptEvent {
    event_hash: u32,
    int_param: i32,
    hash_param: u32,
    _pad0: u32,
    data_context_handle: u32,
    _pad1: u32,
}

// --- 1. `list_item_contact` (`phone/app_contacts/controls/list_item_contact`) ---
#[repr(C, align(8))]
#[derive(Copy, Clone)]
struct MandyContactData {
    object_id: u32,
    contact_name_label: u32,
    contact_icon_tex_id: u64,
    new_contact_visible: u8,
    _pad: [u8; 7],
}

#[repr(C, packed)]
struct MandyContactBlob {
    blob_flags: u8,
    member_count: u16,
    rel_offsets: [u16; 4],
    m_object_id: ParMemberStringData,
    m_name_label: ParMemberStringData,
    m_icon_tex: ParMemberStringData,
    m_new_visible: ParMemberSimpleData,
}

impl MandyContactBlob {
    const fn new() -> Self {
        Self {
            blob_flags: 0,
            member_count: 4,
            rel_offsets: [
                core::mem::offset_of!(Self, m_object_id) as u16,
                core::mem::offset_of!(Self, m_name_label) as u16,
                core::mem::offset_of!(Self, m_icon_tex) as u16,
                core::mem::offset_of!(Self, m_new_visible) as u16,
            ],
            m_object_id: ParMemberStringData::new(HASH_OBJECT_ID, PAR_STR_SUBTYPE_HASH32, 0),
            m_name_label: ParMemberStringData::new(HASH_CONTACT_NAME_LABEL, PAR_STR_SUBTYPE_HASH32, 0),
            m_icon_tex: ParMemberStringData::new(HASH_CONTACT_ICON_TEX_ID, PAR_STR_SUBTYPE_HASH64, 0x0002),
            m_new_visible: ParMemberSimpleData::new(HASH_NEW_CONTACT_VISIBLE, PAR_TYPE_BOOL, 1.0),
        }
    }
}

// --- 2. `list_item_conversation` (`phone/app_text_messenger/controls/list_item_conversation`) ---
#[repr(C, align(8))]
#[derive(Copy, Clone)]
struct MandyConvData {
    object_id: u32,
    header_label: u32,
    body_label: u32,
    _pad0: u32,
    icon_tex_id: u64,
    header_raw_text: *const i8,
    body_raw_text: *const i8,
    has_unread: u8,
    show_app_icon: u8,
    _pad1: [u8; 6],
}

#[repr(C, packed)]
struct MandyConvBlob {
    blob_flags: u8,
    member_count: u16,
    rel_offsets: [u16; 8],
    m_object_id: ParMemberStringData,
    m_has_unread: ParMemberSimpleData,
    m_icon_tex: ParMemberStringData,
    m_header_label: ParMemberStringData,
    m_header_raw: ParMemberStringData,
    m_body_label: ParMemberStringData,
    m_body_raw: ParMemberStringData,
    m_show_app_icon: ParMemberSimpleData,
}

impl MandyConvBlob {
    const fn new() -> Self {
        Self {
            blob_flags: 0,
            member_count: 8,
            rel_offsets: [
                core::mem::offset_of!(Self, m_object_id) as u16,
                core::mem::offset_of!(Self, m_has_unread) as u16,
                core::mem::offset_of!(Self, m_icon_tex) as u16,
                core::mem::offset_of!(Self, m_header_label) as u16,
                core::mem::offset_of!(Self, m_header_raw) as u16,
                core::mem::offset_of!(Self, m_body_label) as u16,
                core::mem::offset_of!(Self, m_body_raw) as u16,
                core::mem::offset_of!(Self, m_show_app_icon) as u16,
            ],
            m_object_id: ParMemberStringData::new(HASH_OBJECT_ID, PAR_STR_SUBTYPE_HASH32, 0),
            m_has_unread: ParMemberSimpleData::new(HASH_HAS_UNREAD_MESSAGES, PAR_TYPE_BOOL, 1.0),
            m_icon_tex: ParMemberStringData::new(HASH_ICON_TILED_TEX_ID, PAR_STR_SUBTYPE_HASH64, 0x0002),
            m_header_label: ParMemberStringData::new(HASH_HEADER_LABEL, PAR_STR_SUBTYPE_HASH32, 0),
            m_header_raw: ParMemberStringData::new(HASH_HEADER_RAW_TEXT, PAR_STR_SUBTYPE_POINTER, 0),
            m_body_label: ParMemberStringData::new(HASH_BODY_LABEL, PAR_STR_SUBTYPE_HASH32, 0),
            m_body_raw: ParMemberStringData::new(HASH_BODY_RAW_TEXT, PAR_STR_SUBTYPE_POINTER, 0),
            m_show_app_icon: ParMemberSimpleData::new(HASH_SHOW_APP_ICON, PAR_TYPE_BOOL, 0.0),
        }
    }
}

// --- 3. `list_item_message_incoming` / `list_item_message_outgoing` ---
#[repr(C, align(8))]
#[derive(Copy, Clone)]
struct MandyMsgData {
    uid: u32,
    sender_name: u32,
    sender_color_index: i32,
    dynamic_content_list_stub: i32,
    sender_tex_id: u64,
    show_sender: u8,
    is_end_of_block: u8,
    _pad: [u8; 6],
}

impl MandyMsgData {
    const fn new(uid: u32, show_sender: u8) -> Self {
        Self {
            uid,
            sender_name: HASH_LABEL_MANDY,
            sender_color_index: 0,
            dynamic_content_list_stub: 1,
            sender_tex_id: 0,
            show_sender,
            is_end_of_block: 1,
            _pad: [0; 6],
        }
    }
}

#[repr(C, packed)]
struct MandyMsgBlob {
    blob_flags: u8,
    member_count: u16,
    rel_offsets: [u16; 7],
    m_uid: ParMemberStringData,
    m_show_sender: ParMemberSimpleData,
    m_sender_name: ParMemberStringData,
    m_sender_color: ParMemberSimpleData,
    m_sender_tex: ParMemberStringData,
    m_end_block: ParMemberSimpleData,
    m_dyn_list: ParMemberSimpleData,
}

impl MandyMsgBlob {
    const fn new() -> Self {
        Self {
            blob_flags: 0,
            member_count: 7,
            rel_offsets: [
                core::mem::offset_of!(Self, m_uid) as u16,
                core::mem::offset_of!(Self, m_show_sender) as u16,
                core::mem::offset_of!(Self, m_sender_name) as u16,
                core::mem::offset_of!(Self, m_sender_color) as u16,
                core::mem::offset_of!(Self, m_sender_tex) as u16,
                core::mem::offset_of!(Self, m_end_block) as u16,
                core::mem::offset_of!(Self, m_dyn_list) as u16,
            ],
            m_uid: ParMemberStringData::new(HASH_UID, PAR_STR_SUBTYPE_HASH32, 0),
            m_show_sender: ParMemberSimpleData::new(HASH_SHOW_SENDER, PAR_TYPE_BOOL, 0.0),
            m_sender_name: ParMemberStringData::new(HASH_SENDER_NAME, PAR_STR_SUBTYPE_HASH32, 0),
            m_sender_color: ParMemberSimpleData::new(HASH_SENDER_COLOR_INDEX, PAR_TYPE_INT32, 0.0),
            m_sender_tex: ParMemberStringData::new(HASH_SENDER_TILED_TEX_ID, PAR_STR_SUBTYPE_HASH64, 0x0002),
            m_end_block: ParMemberSimpleData::new(HASH_IS_END_OF_BLOCK, PAR_TYPE_BOOL, 1.0),
            m_dyn_list: ParMemberSimpleData::new(HASH_DYNAMIC_CONTENT_LIST, PAR_TYPE_INT32, 1.0),
        }
    }
}

// --- 4. `list_item_message_content_bodytext` ---
#[repr(C, align(8))]
#[derive(Copy, Clone)]
struct MandyBodyData {
    primary_text: u32,
    _pad: u32,
    primary_raw_text: *const i8,
}

#[repr(C, packed)]
struct MandyBodyBlob {
    blob_flags: u8,
    member_count: u16,
    rel_offsets: [u16; 2],
    m_primary_text: ParMemberStringData,
    m_primary_raw: ParMemberStringData,
}

impl MandyBodyBlob {
    const fn new() -> Self {
        Self {
            blob_flags: 0,
            member_count: 2,
            rel_offsets: [
                core::mem::offset_of!(Self, m_primary_text) as u16,
                core::mem::offset_of!(Self, m_primary_raw) as u16,
            ],
            m_primary_text: ParMemberStringData::new(HASH_PRIMARY_TEXT, PAR_STR_SUBTYPE_HASH32, 0),
            m_primary_raw: ParMemberStringData::new(HASH_PRIMARY_RAW_TEXT, PAR_STR_SUBTYPE_POINTER, 0),
        }
    }
}

// --- 5. `list_item_message_content_response` (native selectable KB+M & Controller reply bubble!) ---
#[repr(C, align(8))]
struct MandyRespData {
    uid: u32,
    response_text: u32,
    response_raw_text: *const i8,
}

#[repr(C, packed)]
struct MandyRespBlob {
    blob_flags: u8,
    member_count: u16,
    rel_offsets: [u16; 3],
    m_uid: ParMemberStringData,
    m_resp_text: ParMemberStringData,
    m_resp_raw: ParMemberStringData,
}

impl MandyRespBlob {
    const fn new() -> Self {
        Self {
            blob_flags: 0,
            member_count: 3,
            rel_offsets: [
                core::mem::offset_of!(Self, m_uid) as u16,
                core::mem::offset_of!(Self, m_resp_text) as u16,
                core::mem::offset_of!(Self, m_resp_raw) as u16,
            ],
            m_uid: ParMemberStringData::new(HASH_UID, PAR_STR_SUBTYPE_HASH32, 0),
            m_resp_text: ParMemberStringData::new(HASH_RESPONSE_TEXT, PAR_STR_SUBTYPE_HASH32, 0),
            m_resp_raw: ParMemberStringData::new(HASH_RESPONSE_RAW_TEXT, PAR_STR_SUBTYPE_POINTER, 0),
        }
    }
}

// --- 5b. `text_messenger_chatroom` header, avatar, typing indicator, prompt & message list proxy ---
#[repr(C, align(8))]
struct MandyChatData {
    header_label: u32,
    accept_prompt_label: u32,
    back_prompt_label: u32,
    group_member_count: i32,
    conversation_view_data_list: i32,
    _pad0: u32,
    icon_tex_id: u64,
    conversation_view_is_typing: u8,
    accept_prompt_visibility: u8,
    enable_inputs: u8,
    _pad1: [u8; 5],
}

#[repr(C, packed)]
struct MandyChatBlob {
    blob_flags: u8,
    member_count: u16,
    rel_offsets: [u16; 9],
    m_header_label: ParMemberStringData,
    m_icon_tex: ParMemberStringData,
    m_is_typing: ParMemberSimpleData,
    m_group_count: ParMemberSimpleData,
    m_accept_label: ParMemberStringData,
    m_accept_vis: ParMemberSimpleData,
    m_back_label: ParMemberStringData,
    m_enable_inputs: ParMemberSimpleData,
    m_conv_view_list: ParMemberSimpleData,
}

impl MandyChatBlob {
    const fn new() -> Self {
        Self {
            blob_flags: 0,
            member_count: 9,
            rel_offsets: [
                core::mem::offset_of!(Self, m_header_label) as u16,
                core::mem::offset_of!(Self, m_icon_tex) as u16,
                core::mem::offset_of!(Self, m_is_typing) as u16,
                core::mem::offset_of!(Self, m_group_count) as u16,
                core::mem::offset_of!(Self, m_accept_label) as u16,
                core::mem::offset_of!(Self, m_accept_vis) as u16,
                core::mem::offset_of!(Self, m_back_label) as u16,
                core::mem::offset_of!(Self, m_enable_inputs) as u16,
                core::mem::offset_of!(Self, m_conv_view_list) as u16,
            ],
            m_header_label: ParMemberStringData::new(HASH_HEADER_LABEL, PAR_STR_SUBTYPE_HASH32, 0),
            m_icon_tex: ParMemberStringData::new(HASH_ICON_TILED_TEX_ID, PAR_STR_SUBTYPE_HASH64, 0x0002),
            m_is_typing: ParMemberSimpleData::new(HASH_CONVERSATION_VIEW_IS_TYPING, PAR_TYPE_BOOL, 0.0),
            m_group_count: ParMemberSimpleData::new(HASH_GROUP_MEMBER_COUNT, PAR_TYPE_INT32, 0.0),
            m_accept_label: ParMemberStringData::new(HASH_ACCEPT_PROMPT_LABEL, PAR_STR_SUBTYPE_HASH32, 0),
            m_accept_vis: ParMemberSimpleData::new(HASH_ACCEPT_PROMPT_VISIBILITY, PAR_TYPE_BOOL, 1.0),
            m_back_label: ParMemberStringData::new(HASH_BACK_PROMPT_LABEL, PAR_STR_SUBTYPE_HASH32, 0),
            m_enable_inputs: ParMemberSimpleData::new(HASH_ENABLE_INPUTS, PAR_TYPE_BOOL, 1.0),
            m_conv_view_list: ParMemberSimpleData::new(HASH_CONVERSATION_VIEW_DATA_LIST, PAR_TYPE_INT32, 1.0),
        }
    }
}

// --- 6. Parent root container (`IntimacyMandyRoot`) embedding all item structs as `PAR_TYPE_STRUCT` fields ---
#[repr(C, align(8))]
struct MandyRootData {
    contact: MandyContactData,
    conv: MandyConvData,
    chat: MandyChatData,
    msgs: [MandyMsgData; 4],
    bodies: [MandyBodyData; 4],
    resp0: MandyRespData,
    story_contacts: [MandyContactData; STORY_MALE_COUNT],
    story_convs: [MandyConvData; STORY_MALE_COUNT],
}

#[repr(C, packed)]
struct MandyRootBlob {
    blob_flags: u8,
    member_count: u16,
    rel_offsets: [u16; 24],
    m_contact: ParMemberStructData,
    m_conv: ParMemberStructData,
    m_chat: ParMemberStructData,
    m_msg0: ParMemberStructData,
    m_msg1: ParMemberStructData,
    m_msg2: ParMemberStructData,
    m_msg3: ParMemberStructData,
    m_body0: ParMemberStructData,
    m_body1: ParMemberStructData,
    m_body2: ParMemberStructData,
    m_body3: ParMemberStructData,
    m_resp0: ParMemberStructData,
    m_story_contacts: [ParMemberStructData; STORY_MALE_COUNT],
    m_story_convs: [ParMemberStructData; STORY_MALE_COUNT],
}

impl MandyRootBlob {
    const fn new() -> Self {
        let sc_base = core::mem::offset_of!(Self, m_story_contacts);
        let sv_base = core::mem::offset_of!(Self, m_story_convs);
        let ps_sz = core::mem::size_of::<ParMemberStructData>();
        Self {
            blob_flags: 0,
            member_count: 24,
            rel_offsets: [
                core::mem::offset_of!(Self, m_contact) as u16,
                core::mem::offset_of!(Self, m_conv) as u16,
                core::mem::offset_of!(Self, m_chat) as u16,
                core::mem::offset_of!(Self, m_msg0) as u16,
                core::mem::offset_of!(Self, m_msg1) as u16,
                core::mem::offset_of!(Self, m_msg2) as u16,
                core::mem::offset_of!(Self, m_msg3) as u16,
                core::mem::offset_of!(Self, m_body0) as u16,
                core::mem::offset_of!(Self, m_body1) as u16,
                core::mem::offset_of!(Self, m_body2) as u16,
                core::mem::offset_of!(Self, m_body3) as u16,
                core::mem::offset_of!(Self, m_resp0) as u16,
                (sc_base + 0 * ps_sz) as u16,
                (sc_base + 1 * ps_sz) as u16,
                (sc_base + 2 * ps_sz) as u16,
                (sc_base + 3 * ps_sz) as u16,
                (sc_base + 4 * ps_sz) as u16,
                (sc_base + 5 * ps_sz) as u16,
                (sv_base + 0 * ps_sz) as u16,
                (sv_base + 1 * ps_sz) as u16,
                (sv_base + 2 * ps_sz) as u16,
                (sv_base + 3 * ps_sz) as u16,
                (sv_base + 4 * ps_sz) as u16,
                (sv_base + 5 * ps_sz) as u16,
            ],
            m_contact: ParMemberStructData::new_embedded(HASH_FIELD_CONTACT),
            m_conv: ParMemberStructData::new_embedded(HASH_FIELD_CONV),
            m_chat: ParMemberStructData::new_embedded(HASH_FIELD_CHAT),
            m_msg0: ParMemberStructData::new_embedded(HASH_FIELD_MSGS[0]),
            m_msg1: ParMemberStructData::new_embedded(HASH_FIELD_MSGS[1]),
            m_msg2: ParMemberStructData::new_embedded(HASH_FIELD_MSGS[2]),
            m_msg3: ParMemberStructData::new_embedded(HASH_FIELD_MSGS[3]),
            m_body0: ParMemberStructData::new_embedded(HASH_FIELD_BODIES[0]),
            m_body1: ParMemberStructData::new_embedded(HASH_FIELD_BODIES[1]),
            m_body2: ParMemberStructData::new_embedded(HASH_FIELD_BODIES[2]),
            m_body3: ParMemberStructData::new_embedded(HASH_FIELD_BODIES[3]),
            m_resp0: ParMemberStructData::new_embedded(HASH_FIELD_RESP0),
            m_story_contacts: [
                ParMemberStructData::new_embedded(HASH_FIELD_STORY_CONTACTS[0]),
                ParMemberStructData::new_embedded(HASH_FIELD_STORY_CONTACTS[1]),
                ParMemberStructData::new_embedded(HASH_FIELD_STORY_CONTACTS[2]),
                ParMemberStructData::new_embedded(HASH_FIELD_STORY_CONTACTS[3]),
                ParMemberStructData::new_embedded(HASH_FIELD_STORY_CONTACTS[4]),
                ParMemberStructData::new_embedded(HASH_FIELD_STORY_CONTACTS[5]),
            ],
            m_story_convs: [
                ParMemberStructData::new_embedded(HASH_FIELD_STORY_CONVS[0]),
                ParMemberStructData::new_embedded(HASH_FIELD_STORY_CONVS[1]),
                ParMemberStructData::new_embedded(HASH_FIELD_STORY_CONVS[2]),
                ParMemberStructData::new_embedded(HASH_FIELD_STORY_CONVS[3]),
                ParMemberStructData::new_embedded(HASH_FIELD_STORY_CONVS[4]),
                ParMemberStructData::new_embedded(HASH_FIELD_STORY_CONVS[5]),
            ],
        }
    }
}

const fn init_story_contacts() -> [MandyContactData; STORY_MALE_COUNT] {
    let mut out = [MandyContactData {
        object_id: 0,
        contact_name_label: 0,
        contact_icon_tex_id: 0,
        new_contact_visible: 0,
        _pad: [0; 7],
    }; STORY_MALE_COUNT];
    let mut i = 0;
    while i < STORY_MALE_COUNT {
        out[i] = MandyContactData {
            object_id: STORY_MALE_OBJ_ID_BASE + i as u32,
            contact_name_label: TXT_STORY_MALE_NAME_BASE + i as u32,
            contact_icon_tex_id: STORY_MALE_CONTACTS[i].avatar_tex_id,
            new_contact_visible: 1,
            _pad: [0; 7],
        };
        i += 1;
    }
    out
}

const fn init_story_convs() -> [MandyConvData; STORY_MALE_COUNT] {
    let mut out = [MandyConvData {
        object_id: 0,
        header_label: 0,
        body_label: 0,
        _pad0: 0,
        icon_tex_id: 0,
        header_raw_text: core::ptr::null(),
        body_raw_text: core::ptr::null(),
        has_unread: 0,
        show_app_icon: 0,
        _pad1: [0; 6],
    }; STORY_MALE_COUNT];
    let mut i = 0;
    while i < STORY_MALE_COUNT {
        out[i] = MandyConvData {
            object_id: STORY_MALE_OBJ_ID_BASE + i as u32,
            header_label: TXT_STORY_MALE_NAME_BASE + i as u32,
            body_label: TXT_STORY_MALE_PREVIEW_BASE + i as u32,
            _pad0: 0,
            icon_tex_id: STORY_MALE_CONTACTS[i].avatar_tex_id,
            header_raw_text: STORY_MALE_CONTACTS[i].display_name_cstr.as_ptr(),
            body_raw_text: STORY_MALE_CONTACTS[i].preview_cstr.as_ptr(),
            has_unread: 1,
            show_app_icon: 0,
            _pad1: [0; 6],
        };
        i += 1;
    }
    out
}

// Compile-time ABI assertions against `game_scarlett_master.exe` 1.0.2.1
const _: () = {
    assert!(core::mem::size_of::<ParMemberSimpleData>() == 44);
    assert!(core::mem::offset_of!(ParMemberSimpleData, name_hash) == 0x18);
    assert!(core::mem::offset_of!(ParMemberSimpleData, par_type) == 0x1C);
    assert!(core::mem::size_of::<ParMemberStringData>() == 40);
    assert!(core::mem::offset_of!(ParMemberStringData, name_hash) == 0x18);
    assert!(core::mem::offset_of!(ParMemberStringData, par_subtype) == 0x1D);
    assert!(core::mem::size_of::<ParMemberStructData>() == 64);
    assert!(core::mem::offset_of!(ParMemberStructData, name_hash) == 0x18);
    assert!(core::mem::offset_of!(ParMemberStructData, par_type) == 0x1C);
    assert!(core::mem::offset_of!(ParMemberStructData, structure_ptr) == 0x24);
    assert!(core::mem::offset_of!(ParStructureStaticData<1>, blob_ptr) == 0x08);
    assert!(core::mem::offset_of!(ParStructureStaticData<1>, member_offsets) == 0x1A);
    assert!(core::mem::size_of::<PathDataContext>() == 0xE8);
    assert!(core::mem::offset_of!(PathDataContext, path) == 0x10);
    assert!(core::mem::offset_of!(UiDataModelPathBuf, hashes) == 0x10);
    assert!(core::mem::offset_of!(UiDataModelPathBuf, count) == 0xD0);
    assert!(core::mem::offset_of!(UiItemDesc, data_context) == 0x18);
    assert!(core::mem::offset_of!(UiItemDesc, template_hash) == 0x20);
    assert!(core::mem::offset_of!(UiItemDesc, is_selected) == 0x28);
    assert!(core::mem::size_of::<UiScriptEvent>() == 24);
};

// --- Static DataModel root instance & owning `SharedPtr16` handle ---
static ROOT_DATA: SyncCell<MandyRootData> = SyncCell::new(MandyRootData {
    contact: MandyContactData {
        object_id: MANDY_OBJ_ID,
        contact_name_label: HASH_LABEL_MANDY,
        contact_icon_tex_id: 0,
        new_contact_visible: 1,
        _pad: [0; 7],
    },
    conv: MandyConvData {
        object_id: MANDY_OBJ_ID,
        header_label: HASH_LABEL_MANDY,
        body_label: TXT_PREVIEW_IDLE,
        _pad0: 0,
        icon_tex_id: 0,
        header_raw_text: RAW_NAME_MANDY.as_ptr(),
        body_raw_text: RAW_PREVIEW_IDLE.as_ptr(),
        has_unread: 1,
        show_app_icon: 0,
        _pad1: [0; 6],
    },
    chat: MandyChatData {
        header_label: HASH_LABEL_MANDY,
        accept_prompt_label: TXT_PROMPT_SEND,
        back_prompt_label: TXT_PROMPT_BACK,
        group_member_count: 0,
        conversation_view_data_list: 1,
        _pad0: 0,
        icon_tex_id: 0,
        conversation_view_is_typing: 0,
        accept_prompt_visibility: 1,
        enable_inputs: 1,
        _pad1: [0; 5],
    },
    msgs: [
        MandyMsgData::new(MANDY_MSG_UID_BASE, 1),     // [0] Mandy opening text
        MandyMsgData::new(MANDY_MSG_UID_BASE + 1, 0), // [1] Jason outgoing invite
        MandyMsgData::new(MANDY_MSG_UID_BASE + 2, 1), // [2] Mandy typing / reply
        MandyMsgData::new(MANDY_MSG_UID_BASE + 3, 1), // [3] Reserved
    ],
    bodies: [
        MandyBodyData {
            primary_text: TXT_MSG_OPENING,
            _pad: 0,
            primary_raw_text: RAW_MSG_OPENING.as_ptr(),
        },
        MandyBodyData {
            primary_text: TXT_MSG_JASON_INVITE,
            _pad: 0,
            primary_raw_text: RAW_MSG_JASON_INVITE.as_ptr(),
        },
        MandyBodyData {
            primary_text: TXT_MSG_TYPING_STATUS,
            _pad: 0,
            primary_raw_text: RAW_MSG_TYPING.as_ptr(),
        },
        MandyBodyData {
            primary_text: TXT_MSG_MANDY_REPLY,
            _pad: 0,
            primary_raw_text: RAW_MSG_MANDY_REPLY.as_ptr(),
        },
    ],
    resp0: MandyRespData {
        uid: MANDY_RESP_INVITE_UID,
        response_text: TXT_RESP_INVITE,
        response_raw_text: RAW_RESP_INVITE.as_ptr(),
    },
    story_contacts: init_story_contacts(),
    story_convs: init_story_convs(),
});

static CONTACT_BLOB: SyncCell<MandyContactBlob> = SyncCell::new(MandyContactBlob::new());
static CONV_BLOB: SyncCell<MandyConvBlob> = SyncCell::new(MandyConvBlob::new());
static CHAT_BLOB: SyncCell<MandyChatBlob> = SyncCell::new(MandyChatBlob::new());
static MSG_BLOB: SyncCell<MandyMsgBlob> = SyncCell::new(MandyMsgBlob::new());
static BODY_BLOB: SyncCell<MandyBodyBlob> = SyncCell::new(MandyBodyBlob::new());
static RESP_BLOB: SyncCell<MandyRespBlob> = SyncCell::new(MandyRespBlob::new());
static ROOT_BLOB: SyncCell<MandyRootBlob> = SyncCell::new(MandyRootBlob::new());

static CONTACT_STATIC: SyncCell<ParStructureStaticData<4>> = SyncCell::new(ParStructureStaticData {
    par_struct: 0,
    blob_ptr: 0,
    struct_name_hash: HASH_STRUCT_MANDY_CONTACT,
    struct_size: core::mem::size_of::<MandyContactData>() as u32,
    flags: 0x0180,
    member_offsets: [
        core::mem::offset_of!(MandyContactData, object_id) as u32,
        core::mem::offset_of!(MandyContactData, contact_name_label) as u32,
        core::mem::offset_of!(MandyContactData, contact_icon_tex_id) as u32,
        core::mem::offset_of!(MandyContactData, new_contact_visible) as u32,
    ],
});

static CONV_STATIC: SyncCell<ParStructureStaticData<8>> = SyncCell::new(ParStructureStaticData {
    par_struct: 0,
    blob_ptr: 0,
    struct_name_hash: HASH_STRUCT_MANDY_CONV,
    struct_size: core::mem::size_of::<MandyConvData>() as u32,
    flags: 0x0180,
    member_offsets: [
        core::mem::offset_of!(MandyConvData, object_id) as u32,
        core::mem::offset_of!(MandyConvData, has_unread) as u32,
        core::mem::offset_of!(MandyConvData, icon_tex_id) as u32,
        core::mem::offset_of!(MandyConvData, header_label) as u32,
        core::mem::offset_of!(MandyConvData, header_raw_text) as u32,
        core::mem::offset_of!(MandyConvData, body_label) as u32,
        core::mem::offset_of!(MandyConvData, body_raw_text) as u32,
        core::mem::offset_of!(MandyConvData, show_app_icon) as u32,
    ],
});

static MSG_STATIC: SyncCell<ParStructureStaticData<7>> = SyncCell::new(ParStructureStaticData {
    par_struct: 0,
    blob_ptr: 0,
    struct_name_hash: 0x5B4A_91C2, // unique parStructure hash for MandyMsgData
    struct_size: core::mem::size_of::<MandyMsgData>() as u32,
    flags: 0x0180,
    member_offsets: [
        core::mem::offset_of!(MandyMsgData, uid) as u32,
        core::mem::offset_of!(MandyMsgData, show_sender) as u32,
        core::mem::offset_of!(MandyMsgData, sender_name) as u32,
        core::mem::offset_of!(MandyMsgData, sender_color_index) as u32,
        core::mem::offset_of!(MandyMsgData, sender_tex_id) as u32,
        core::mem::offset_of!(MandyMsgData, is_end_of_block) as u32,
        core::mem::offset_of!(MandyMsgData, dynamic_content_list_stub) as u32,
    ],
});

static BODY_STATIC: SyncCell<ParStructureStaticData<2>> = SyncCell::new(ParStructureStaticData {
    par_struct: 0,
    blob_ptr: 0,
    struct_name_hash: 0x5B4A_91C3, // unique parStructure hash for MandyBodyData
    struct_size: core::mem::size_of::<MandyBodyData>() as u32,
    flags: 0x0180,
    member_offsets: [
        core::mem::offset_of!(MandyBodyData, primary_text) as u32,
        core::mem::offset_of!(MandyBodyData, primary_raw_text) as u32,
    ],
});

static RESP_STATIC: SyncCell<ParStructureStaticData<3>> = SyncCell::new(ParStructureStaticData {
    par_struct: 0,
    blob_ptr: 0,
    struct_name_hash: HASH_STRUCT_MANDY_RESP,
    struct_size: core::mem::size_of::<MandyRespData>() as u32,
    flags: 0x0180,
    member_offsets: [
        core::mem::offset_of!(MandyRespData, uid) as u32,
        core::mem::offset_of!(MandyRespData, response_text) as u32,
        core::mem::offset_of!(MandyRespData, response_raw_text) as u32,
    ],
});

static CHAT_STATIC: SyncCell<ParStructureStaticData<9>> = SyncCell::new(ParStructureStaticData {
    par_struct: 0,
    blob_ptr: 0,
    struct_name_hash: HASH_STRUCT_MANDY_CHAT,
    struct_size: core::mem::size_of::<MandyChatData>() as u32,
    flags: 0x0180,
    member_offsets: [
        core::mem::offset_of!(MandyChatData, header_label) as u32,
        core::mem::offset_of!(MandyChatData, icon_tex_id) as u32,
        core::mem::offset_of!(MandyChatData, conversation_view_is_typing) as u32,
        core::mem::offset_of!(MandyChatData, group_member_count) as u32,
        core::mem::offset_of!(MandyChatData, accept_prompt_label) as u32,
        core::mem::offset_of!(MandyChatData, accept_prompt_visibility) as u32,
        core::mem::offset_of!(MandyChatData, back_prompt_label) as u32,
        core::mem::offset_of!(MandyChatData, enable_inputs) as u32,
        core::mem::offset_of!(MandyChatData, conversation_view_data_list) as u32,
    ],
});

static ROOT_STATIC: SyncCell<ParStructureStaticData<24>> = SyncCell::new(ParStructureStaticData {
    par_struct: 0,
    blob_ptr: 0,
    struct_name_hash: HASH_ROOT_MANDY,
    struct_size: core::mem::size_of::<MandyRootData>() as u32,
    flags: 0x0180,
    member_offsets: [
        core::mem::offset_of!(MandyRootData, contact) as u32,
        core::mem::offset_of!(MandyRootData, conv) as u32,
        core::mem::offset_of!(MandyRootData, chat) as u32,
        (core::mem::offset_of!(MandyRootData, msgs) + 0 * core::mem::size_of::<MandyMsgData>()) as u32,
        (core::mem::offset_of!(MandyRootData, msgs) + 1 * core::mem::size_of::<MandyMsgData>()) as u32,
        (core::mem::offset_of!(MandyRootData, msgs) + 2 * core::mem::size_of::<MandyMsgData>()) as u32,
        (core::mem::offset_of!(MandyRootData, msgs) + 3 * core::mem::size_of::<MandyMsgData>()) as u32,
        (core::mem::offset_of!(MandyRootData, bodies) + 0 * core::mem::size_of::<MandyBodyData>()) as u32,
        (core::mem::offset_of!(MandyRootData, bodies) + 1 * core::mem::size_of::<MandyBodyData>()) as u32,
        (core::mem::offset_of!(MandyRootData, bodies) + 2 * core::mem::size_of::<MandyBodyData>()) as u32,
        (core::mem::offset_of!(MandyRootData, bodies) + 3 * core::mem::size_of::<MandyBodyData>()) as u32,
        core::mem::offset_of!(MandyRootData, resp0) as u32,
        (core::mem::offset_of!(MandyRootData, story_contacts) + 0 * core::mem::size_of::<MandyContactData>()) as u32,
        (core::mem::offset_of!(MandyRootData, story_contacts) + 1 * core::mem::size_of::<MandyContactData>()) as u32,
        (core::mem::offset_of!(MandyRootData, story_contacts) + 2 * core::mem::size_of::<MandyContactData>()) as u32,
        (core::mem::offset_of!(MandyRootData, story_contacts) + 3 * core::mem::size_of::<MandyContactData>()) as u32,
        (core::mem::offset_of!(MandyRootData, story_contacts) + 4 * core::mem::size_of::<MandyContactData>()) as u32,
        (core::mem::offset_of!(MandyRootData, story_contacts) + 5 * core::mem::size_of::<MandyContactData>()) as u32,
        (core::mem::offset_of!(MandyRootData, story_convs) + 0 * core::mem::size_of::<MandyConvData>()) as u32,
        (core::mem::offset_of!(MandyRootData, story_convs) + 1 * core::mem::size_of::<MandyConvData>()) as u32,
        (core::mem::offset_of!(MandyRootData, story_convs) + 2 * core::mem::size_of::<MandyConvData>()) as u32,
        (core::mem::offset_of!(MandyRootData, story_convs) + 3 * core::mem::size_of::<MandyConvData>()) as u32,
        (core::mem::offset_of!(MandyRootData, story_convs) + 4 * core::mem::size_of::<MandyConvData>()) as u32,
        (core::mem::offset_of!(MandyRootData, story_convs) + 5 * core::mem::size_of::<MandyConvData>()) as u32,
    ],
});

static OWN_ROOT_SP: SyncCell<SharedPtr16> = SyncCell::new(SharedPtr16 { ptr: 0, ctrl: 0 });

// =================================================================================================
// DataModel registration & notification helpers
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

/// Read-only probe of `g_UIDataModelMgr`'s SwissTable (`+0x18` group_count, `+0x20` groups ptr,
/// `0x190`-byte groups: 16 ctrl bytes + 16x24B entries `{ u32 hash, u32 pad, usize iface_ptr, usize ctrl_ptr }`).
fn find_root_in_swisstable_readonly(ui_mgr: usize, root_hash: u32) -> Option<(usize, i32)> {
    let group_count = unsafe { rd::<u32>(ui_mgr + 0x18)? };
    let groups_ptr = unsafe { rd::<usize>(ui_mgr + 0x20)? };
    if group_count == 0 || !is_valid_ptr(groups_ptr) {
        return None;
    }
    let mask = group_count.wrapping_sub(1);
    let tag = (root_hash & 0x7F) as u8;
    let mut g = (root_hash >> 7) & mask;
    for _ in 0..group_count.min(4096) {
        let g_addr = groups_ptr + (g as usize) * 0x190;
        let ctrl = unsafe { rd::<[u8; 16]>(g_addr)? };
        for slot in 0..16usize {
            if ctrl[slot] == tag {
                let entry_addr = g_addr + 0x10 + slot * 0x18;
                if unsafe { rd::<u32>(entry_addr) } == Some(root_hash) {
                    let iface = unsafe { rd::<usize>(entry_addr + 0x08).unwrap_or(0) };
                    let cb = unsafe { rd::<usize>(entry_addr + 0x10).unwrap_or(0) };
                    let strong = if is_valid_ptr(cb) {
                        unsafe { rd::<i32>(cb + 0x08).unwrap_or(-1) }
                    } else {
                        -1
                    };
                    return Some((iface, strong));
                }
            }
        }
        if ctrl.contains(&0x80) {
            return None;
        }
        g = g.wrapping_add(1) & mask;
    }
    None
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

    // Increment strong refcount (`ctrl + 8`) before passing to `RegisterRoot`, which decrements it.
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

/// Registers our native Mandy DataModel roots once on GTA 6's UI thread.
fn ensure_registered_ui_thread() -> bool {
    if REGISTERED.load(Ordering::Acquire) {
        return true;
    }
    let b = base();
    if b == 0 {
        return false;
    }
    let Some(ui_mgr) = get_ui_datamodel_mgr(b) else {
        if !LOGGED_REG_FAIL.swap(true, Ordering::Relaxed) {
            tracing::warn!("intimacy/phone: ensure_registered_ui_thread deferred (g_UIDataModelMgr not ready)");
        }
        return false;
    };
    let Some(par_mgr) = (unsafe { rd::<usize>(b + RVA_PAR_MANAGER_PTR) }) else {
        return false;
    };
    if !is_valid_ptr(par_mgr) {
        if !LOGGED_REG_FAIL.swap(true, Ordering::Relaxed) {
            tracing::warn!("intimacy/phone: ensure_registered_ui_thread deferred (parManager null)");
        }
        return false;
    }
    let rw_attr_ptr = b + RVA_PAR_ATTR_BINDING_RW;
    if unsafe { rd::<usize>(rw_attr_ptr) } != Some(b + RVA_PAR_ATTR_BINDING_RW_VTABLE) {
        if !LOGGED_REG_FAIL.swap(true, Ordering::Relaxed) {
            tracing::warn!("intimacy/phone: ensure_registered_ui_thread failed (rw_attr vtable mismatch)");
        }
        return false;
    }
    if REGISTERING
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return REGISTERED.load(Ordering::Acquire);
    }

    unsafe {
        let hash64: unsafe extern "win64" fn(u32, *const i8) -> u64 =
            core::mem::transmute(b + RVA_HASH64_NS);
        let mandy_avatar = {
            let h = hash64(2, c"CONTACT_MANDY".as_ptr());
            if h != 0 { h } else { hash64(2, c"CONTACT_DEFAULT".as_ptr()) }
        };
        MANDY_AVATAR_TEX_ID.store(mandy_avatar, Ordering::Release);

        let root = &mut *ROOT_DATA.get();
        root.contact.contact_icon_tex_id = mandy_avatar;
        root.conv.icon_tex_id = mandy_avatar;
        if ACTIVE_ESCORT_IDX.load(Ordering::Acquire) < 0 {
            root.chat.icon_tex_id = mandy_avatar;
            for m in root.msgs.iter_mut() {
                m.sender_tex_id = mandy_avatar;
            }
        }

        let Some(contact_ps) =
            register_par_structure(b, CONTACT_STATIC.get(), CONTACT_BLOB.get() as *mut u8, rw_attr_ptr)
        else {
            REGISTERING.store(false, Ordering::Release);
            return false;
        };
        let Some(conv_ps) =
            register_par_structure(b, CONV_STATIC.get(), CONV_BLOB.get() as *mut u8, rw_attr_ptr)
        else {
            REGISTERING.store(false, Ordering::Release);
            return false;
        };
        let Some(chat_ps) =
            register_par_structure(b, CHAT_STATIC.get(), CHAT_BLOB.get() as *mut u8, rw_attr_ptr)
        else {
            REGISTERING.store(false, Ordering::Release);
            return false;
        };
        let Some(msg_ps) =
            register_par_structure(b, MSG_STATIC.get(), MSG_BLOB.get() as *mut u8, rw_attr_ptr)
        else {
            REGISTERING.store(false, Ordering::Release);
            return false;
        };
        let Some(body_ps) =
            register_par_structure(b, BODY_STATIC.get(), BODY_BLOB.get() as *mut u8, rw_attr_ptr)
        else {
            REGISTERING.store(false, Ordering::Release);
            return false;
        };
        let Some(resp_ps) =
            register_par_structure(b, RESP_STATIC.get(), RESP_BLOB.get() as *mut u8, rw_attr_ptr)
        else {
            REGISTERING.store(false, Ordering::Release);
            return false;
        };

        // Patch embedded `structure_ptr` (+0x24) on each `ParMemberStructData` in `ROOT_BLOB` before registration.
        let rb = ROOT_BLOB.get();
        core::ptr::write_unaligned(core::ptr::addr_of_mut!((*rb).m_contact.structure_ptr), contact_ps as u64);
        core::ptr::write_unaligned(core::ptr::addr_of_mut!((*rb).m_conv.structure_ptr), conv_ps as u64);
        core::ptr::write_unaligned(core::ptr::addr_of_mut!((*rb).m_chat.structure_ptr), chat_ps as u64);
        core::ptr::write_unaligned(core::ptr::addr_of_mut!((*rb).m_msg0.structure_ptr), msg_ps as u64);
        core::ptr::write_unaligned(core::ptr::addr_of_mut!((*rb).m_msg1.structure_ptr), msg_ps as u64);
        core::ptr::write_unaligned(core::ptr::addr_of_mut!((*rb).m_msg2.structure_ptr), msg_ps as u64);
        core::ptr::write_unaligned(core::ptr::addr_of_mut!((*rb).m_msg3.structure_ptr), msg_ps as u64);
        core::ptr::write_unaligned(core::ptr::addr_of_mut!((*rb).m_body0.structure_ptr), body_ps as u64);
        core::ptr::write_unaligned(core::ptr::addr_of_mut!((*rb).m_body1.structure_ptr), body_ps as u64);
        core::ptr::write_unaligned(core::ptr::addr_of_mut!((*rb).m_body2.structure_ptr), body_ps as u64);
        core::ptr::write_unaligned(core::ptr::addr_of_mut!((*rb).m_body3.structure_ptr), body_ps as u64);
        core::ptr::write_unaligned(core::ptr::addr_of_mut!((*rb).m_resp0.structure_ptr), resp_ps as u64);
        for i in 0..STORY_MALE_COUNT {
            core::ptr::write_unaligned(
                core::ptr::addr_of_mut!((*rb).m_story_contacts[i].structure_ptr),
                contact_ps as u64,
            );
            core::ptr::write_unaligned(
                core::ptr::addr_of_mut!((*rb).m_story_convs[i].structure_ptr),
                conv_ps as u64,
            );
        }

        let Some(root_ps) = register_par_structure(b, ROOT_STATIC.get(), rb as *mut u8, rw_attr_ptr) else {
            REGISTERING.store(false, Ordering::Release);
            return false;
        };

        let ok = bind_and_register_node(
            b,
            ui_mgr,
            HASH_ROOT_MANDY,
            root_ps,
            ROOT_DATA.get() as usize,
            OWN_ROOT_SP.get(),
        );

        if ok {
            REGISTERED.store(true, Ordering::Release);
            let owner_tid = rd::<u64>(ui_mgr + 0x08).unwrap_or(0);
            let root_members = rd::<u16>(root_ps + 0x28).unwrap_or(0);
            let contact_members = rd::<u16>(contact_ps + 0x28).unwrap_or(0);
            let conv_members = rd::<u16>(conv_ps + 0x28).unwrap_or(0);
            let sw_root = find_root_in_swisstable_readonly(ui_mgr, HASH_ROOT_MANDY);
            tracing::info!(
                "intimacy/phone: registered IntimacyMandyRoot (avatar={mandy_avatar:#018x}, ui_owner_tid={owner_tid:#x}, members=root:{root_members}/contact:{contact_members}/conv:{conv_members}, swiss_root={sw_root:?})"
            );
        } else {
            tracing::warn!("intimacy/phone: partial failure registering Mandy DataModel roots");
        }
    }

    REGISTERING.store(false, Ordering::Release);
    REGISTERED.load(Ordering::Acquire)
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
// UI Item Creator helpers (`0x14100C570`, `0x14100C610`, `0x141998390`, `0x14230EAA0`)
// =================================================================================================

/// Queries `IUIDataModelNode::GetPath` (`vtable[+0x80]`, `0x14153FDA0`) on `source_node`.
unsafe fn read_node_path(node: usize) -> Option<(u32, u32, u32, i32)> {
    if !is_valid_ptr(node) {
        return None;
    }
    let vt = unsafe { rd::<usize>(node)? };
    if !is_valid_ptr(vt) {
        return None;
    }
    let get_path_fn = unsafe { rd::<usize>(vt + 0x80)? };
    if !is_valid_ptr(get_path_fn) {
        return None;
    }
    let mut buf = UiDataModelPathBuf::empty();
    let f: unsafe extern "win64" fn(usize, *mut UiDataModelPathBuf) =
        unsafe { core::mem::transmute(get_path_fn) };
    unsafe { f(node, &mut buf) };
    if buf.count >= 3 {
        Some((buf.hashes[0], buf.hashes[1], buf.hashes[2], buf.count))
    } else if buf.count == 2 {
        Some((buf.hashes[0], buf.hashes[1], 0, 2))
    } else if buf.count == 1 {
        Some((buf.hashes[0], 0, 0, 1))
    } else {
        None
    }
}

/// Resolves `target_container` from `target_ui_obj` using the exact `0x14100C58B..0x14100C599` sequence.
unsafe fn query_target_container(b: usize, target_ui_obj: usize) -> Option<usize> {
    if !is_valid_ptr(target_ui_obj) {
        return None;
    }
    let mut iface_id = 0u32;
    let get_iface: unsafe extern "win64" fn(*mut u32) =
        unsafe { core::mem::transmute(b + RVA_UI_GET_CONTAINER_IFACE_ID) };
    unsafe { get_iface(&mut iface_id) };
    let vt = unsafe { rd::<usize>(target_ui_obj)? };
    if !is_valid_ptr(vt) {
        return None;
    }
    let qi = unsafe { rd::<usize>(vt + 8)? };
    if !is_valid_ptr(qi) {
        return None;
    }
    let qi_fn: unsafe extern "win64" fn(usize, *const u32) -> usize = unsafe { core::mem::transmute(qi) };
    let container = unsafe { qi_fn(target_ui_obj, &iface_id) };
    is_valid_ptr(container).then_some(container)
}

/// Read-only probe of `creator`'s `DataTemplates` SwissTable (`0x14230EAA0` layout:
/// `table = [creator + 0x20]`, `groups_count = [table + 0x18]`, `groups = [table + 0x20]`,
/// 16-slot groups of stride `0x90` with 8-byte `(key: u32, prefab: u32)` entries at `+0x10`).
unsafe fn template_table_contains(creator: usize, key: u32) -> bool {
    let Some(table) = (unsafe { rd::<usize>(creator + 0x20) }).filter(|&p| is_valid_ptr(p)) else {
        return false;
    };
    let group_count = unsafe { rd::<u32>(table + 0x18).unwrap_or(0) };
    if group_count == 0 || !group_count.is_power_of_two() {
        return false;
    }
    let Some(groups) = (unsafe { rd::<usize>(table + 0x20) }).filter(|&p| is_valid_ptr(p)) else {
        return false;
    };
    let mask = group_count - 1;
    let tag = (key & 0x7F) as u8;
    let mut g = (key >> 7) & mask;
    for _ in 0..group_count.min(64) {
        let g_addr = groups + (g as usize) * 0x90;
        let Some(ctrl) = (unsafe { rd::<[u8; 16]>(g_addr) }) else {
            return false;
        };
        let mut has_empty = false;
        for slot in 0..16 {
            let b = ctrl[slot];
            if b == tag {
                if unsafe { rd::<u32>(g_addr + 0x10 + slot * 8) } == Some(key) {
                    return true;
                }
            } else if (b as i8) < 0 {
                has_empty = true;
            }
        }
        if has_empty {
            return false;
        }
        g = (g + 1) & mask;
    }
    false
}

/// Picks whichever of `(ci_hash, cs_hash)` exists in `creator`'s live `DataTemplates` SwissTable.
unsafe fn pick_template_hash(creator: usize, ci_hash: u32, cs_hash: u32) -> u32 {
    if unsafe { template_table_contains(creator, ci_hash) } {
        ci_hash
    } else if unsafe { template_table_contains(creator, cs_hash) } {
        cs_hash
    } else {
        // Default to CI_JOAAT (`atHashString` namespace 0), matching `atHashStringNamespace::Hash(0, s)`.
        ci_hash
    }
}

#[inline]
fn is_mandy_chatroom_prop(prop_hash: u32) -> bool {
    matches!(
        prop_hash,
        HASH_HEADER_LABEL
            | HASH_ICON_TILED_TEX_ID
            | HASH_CONVERSATION_VIEW_IS_TYPING
            | HASH_GROUP_MEMBER_COUNT
            | HASH_ACCEPT_PROMPT_LABEL
            | HASH_ACCEPT_PROMPT_VISIBILITY
            | HASH_BACK_PROMPT_LABEL
            | HASH_ENABLE_INPUTS
            | HASH_CONVERSATION_VIEW_DATA_LIST
    )
}

fn sync_chat_header_props(is_typing: bool, accept_visible: bool) {
    let escort_idx = ACTIVE_ESCORT_IDX.load(Ordering::Acquire);
    unsafe {
        let root = &mut *ROOT_DATA.get();
        if let Some(partner) = active_partner_info(escort_idx) {
            root.chat.header_label = partner.name_label_hash;
            root.chat.icon_tex_id = partner.portrait_tex_id;
        } else {
            root.chat.header_label = HASH_LABEL_MANDY;
            let mandy_tex = MANDY_AVATAR_TEX_ID.load(Ordering::Acquire);
            if mandy_tex != 0 {
                root.chat.icon_tex_id = mandy_tex;
            }
        }
        root.chat.group_member_count = 0;
        root.chat.conversation_view_is_typing = u8::from(is_typing);
        root.chat.accept_prompt_label = TXT_PROMPT_SEND;
        root.chat.accept_prompt_visibility = u8::from(accept_visible);
        root.chat.back_prompt_label = TXT_PROMPT_BACK;
        root.chat.enable_inputs = 1;
    }
    notify_datamodel_property(&[HASH_ROOT_MANDY, HASH_FIELD_CHAT, HASH_CONVERSATION_VIEW_IS_TYPING]);
    notify_datamodel_property(&[HASH_ROOT_MANDY, HASH_FIELD_CHAT, HASH_ACCEPT_PROMPT_VISIBILITY]);
}

/// Detour of `UIDataModelPath::Canonicalize(path_buf: *mut UiDataModelPathBuf)` (`0x141911CB0`).
pub unsafe extern "win64" fn hook_ui_datamodel_path_canonicalize(path_ptr: usize) {
    let orig = ORIG_UI_DATAMODEL_PATH_CANONICALIZE.load(Ordering::Acquire);
    if orig != 0 {
        let f: unsafe extern "win64" fn(usize) = unsafe { core::mem::transmute(orig) };
        unsafe { f(path_ptr) };
    }
    if unsafe { crate::fappages::maybe_redirect_news_path(path_ptr) } {
        return;
    }
    if unsafe { crate::pester::maybe_redirect_dating_path(path_ptr) } {
        return;
    }
    let chat_allowed = should_expose_mandy() || is_escort_chat_active();
    if !MANDY_CHAT_OPEN.load(Ordering::Acquire) || !chat_allowed || !is_valid_ptr(path_ptr) {
        return;
    }
    let Some(span_ptr) = (unsafe { rd::<usize>(path_ptr) }) else {
        return;
    };
    let Some(span_len) = (unsafe { rd::<usize>(path_ptr + 0x08) }) else {
        return;
    };
    if span_len != 2 || !is_valid_ptr(span_ptr) {
        return;
    }
    let Some(h0) = (unsafe { rd::<u32>(span_ptr) }) else {
        return;
    };
    if h0 != HASH_UI_TEXT_MESSENGER_APP {
        return;
    }
    let Some(h1) = (unsafe { rd::<u32>(span_ptr + 4) }) else {
        return;
    };
    if !is_mandy_chatroom_prop(h1) || !ensure_registered_ui_thread() {
        return;
    }

    unsafe {
        let hashes_ptr = (path_ptr + 0x10) as *mut u32;
        core::ptr::write(hashes_ptr.add(0), HASH_ROOT_MANDY);
        core::ptr::write(hashes_ptr.add(1), HASH_FIELD_CHAT);
        core::ptr::write(hashes_ptr.add(2), h1);
        core::ptr::write(path_ptr as *mut usize, hashes_ptr as usize);
        core::ptr::write((path_ptr + 0x08) as *mut usize, 3usize);
        core::ptr::write((path_ptr + 0xD0) as *mut i32, 3i32);
    }

    if LOGGED_CHAT_REDIRECTS.load(Ordering::Relaxed) < 24 {
        LOGGED_CHAT_REDIRECTS.fetch_add(1, Ordering::Relaxed);
        tracing::info!(
            "intimacy/phone: routed UiTextMessengerApp.{h1:#010x} -> IntimacyMandyRoot._chat.{h1:#010x}"
        );
    }
}

/// Instantiates a native prefab item bound to `[IntimacyMandyRoot, field_hash]` and inserts it into
/// `target_container` at `index` using Rockstar's own `CreateAndInsertUIItem` (`0x141998390`).
unsafe fn insert_native_ui_item_ex(
    b: usize,
    creator: usize,
    target_container: usize,
    field_hash: u32,
    template_hash: u32,
    index: u32,
    is_selected: u8,
) {
    let mut ctx = PathDataContext {
        vtable: b + RVA_UI_PATH_DATA_CONTEXT_VTABLE,
        refcount: 1,
        _pad: 0,
        path: UiDataModelPathBuf::pair(HASH_ROOT_MANDY, field_hash),
    };
    ctx.path.fix_span_ptr();

    let desc = UiItemDesc {
        _unused: [0; 3],
        data_context: (&ctx as *const PathDataContext) as usize,
        template_hash,
        _pad: 0,
        is_selected,
        _pad2: [0; 7],
    };

    let create_item: unsafe extern "win64" fn(usize, usize, *const UiItemDesc, u32) =
        unsafe { core::mem::transmute(b + RVA_UI_ITEM_CREATOR_CREATE_ITEM) };
    unsafe { create_item(creator, target_container, &desc, index) };
}

#[inline]
unsafe fn insert_native_ui_item(
    b: usize,
    creator: usize,
    target_container: usize,
    field_hash: u32,
    template_hash: u32,
    index: u32,
) {
    unsafe { insert_native_ui_item_ex(b, creator, target_container, field_hash, template_hash, index, 0) };
}

unsafe fn clear_ui_items(b: usize, creator: usize, target_container: usize) {
    let clear: unsafe extern "win64" fn(usize, usize) =
        unsafe { core::mem::transmute(b + RVA_UI_ITEM_CREATOR_CLEAR_ITEMS) };
    unsafe { clear(creator, target_container) };
}

/// Populates Mandy's native WhatUp! chatroom (`IntimacyMandyRoot._chat._conversationViewDataList`) with
/// Rockstar's own `IncomingMessage`, `OutgoingMessage`, and selectable `Response` prefabs.
unsafe fn populate_mandy_chatroom(b: usize, creator: usize, container: usize) {
    unsafe { clear_ui_items(b, creator, container) };
    let tpl_in = unsafe { pick_template_hash(creator, HASH_TPL_INCOMING_CI, HASH_TPL_INCOMING_CS) };
    let tpl_out = unsafe { pick_template_hash(creator, HASH_TPL_OUTGOING_CI, HASH_TPL_OUTGOING_CS) };
    let tpl_resp = unsafe { pick_template_hash(creator, HASH_TPL_RESPONSE_CI, HASH_TPL_RESPONSE_CS) };

    let state = ChatState::from_u8(CHAT_STATE.load(Ordering::Acquire));
    let escort_idx = ACTIVE_ESCORT_IDX.load(Ordering::Acquire);
    let partner = active_partner_info(escort_idx);
    let (lbl_open, raw_open, lbl_resp, raw_resp, lbl_jason, raw_jason, lbl_reply, raw_reply, lbl_again, raw_again) =
        if let Some(p) = partner {
            let near_crib = local_player_ped()
                .and_then(crate::rva::entity_world_pos)
                .is_some_and(|pos| crate::bootycall::select_spawn_mode_live(pos) == crate::bootycall::SpawnMode::WalkUpAtJasonsCrib);
            let reply_cstr = if near_crib { p.chat_reply_crib_cstr } else { p.chat_reply_spot_cstr };
            (
                TXT_ESCORT_OPENING,
                p.chat_opening_cstr.as_ptr(),
                TXT_ESCORT_RESP,
                p.chat_resp_cstr.as_ptr(),
                TXT_ESCORT_JASON_MSG,
                p.chat_jason_cstr.as_ptr(),
                TXT_ESCORT_REPLY,
                reply_cstr.as_ptr(),
                TXT_ESCORT_RESP_AGAIN,
                p.chat_resp_again_cstr.as_ptr(),
            )
        } else {
            (
                TXT_MSG_OPENING,
                RAW_MSG_OPENING.as_ptr(),
                TXT_RESP_INVITE,
                RAW_RESP_INVITE.as_ptr(),
                TXT_MSG_JASON_INVITE,
                RAW_MSG_JASON_INVITE.as_ptr(),
                TXT_MSG_MANDY_REPLY,
                RAW_MSG_MANDY_REPLY.as_ptr(),
                TXT_RESP_INVITE_AGAIN,
                RAW_RESP_INVITE_AGAIN.as_ptr(),
            )
        };
    let mut idx = 0u32;

    // [0] Opening incoming text
    unsafe {
        let root = &mut *ROOT_DATA.get();
        root.bodies[0].primary_text = lbl_open;
        root.bodies[0].primary_raw_text = raw_open;
        insert_native_ui_item(b, creator, container, HASH_FIELD_MSGS[0], tpl_in, idx);
    }
    idx += 1;

    match state {
        ChatState::ReadyToInvite => {
            unsafe {
                let root = &mut *ROOT_DATA.get();
                root.resp0.response_text = lbl_resp;
                root.resp0.response_raw_text = raw_resp;
                insert_native_ui_item_ex(b, creator, container, HASH_FIELD_RESP0, tpl_resp, idx, 1);
            }
        }
        ChatState::MandyTyping => {
            unsafe {
                let root = &mut *ROOT_DATA.get();
                root.bodies[1].primary_text = lbl_jason;
                root.bodies[1].primary_raw_text = raw_jason;
                insert_native_ui_item(b, creator, container, HASH_FIELD_MSGS[1], tpl_out, idx);
            }
        }
        ChatState::InviteAccepted => {
            unsafe {
                let root = &mut *ROOT_DATA.get();
                root.bodies[1].primary_text = lbl_jason;
                root.bodies[1].primary_raw_text = raw_jason;
                insert_native_ui_item(b, creator, container, HASH_FIELD_MSGS[1], tpl_out, idx);
                idx += 1;
                root.bodies[2].primary_text = lbl_reply;
                root.bodies[2].primary_raw_text = raw_reply;
                insert_native_ui_item(b, creator, container, HASH_FIELD_MSGS[2], tpl_in, idx);
                idx += 1;
                root.resp0.response_text = lbl_again;
                root.resp0.response_raw_text = raw_again;
                insert_native_ui_item_ex(b, creator, container, HASH_FIELD_RESP0, tpl_resp, idx, 1);
            }
        }
    }

    if state != ChatState::MandyTyping {
        LAST_FOCUSED_OBJ_ID.store(MANDY_RESP_INVITE_UID, Ordering::Release);
    }

    tracing::info!(
        "intimacy/phone: populated Mandy WhatUp! chatroom (state={state:?}, tpl_in={tpl_in:#010x}, tpl_out={tpl_out:#010x}, tpl_resp={tpl_resp:#010x})"
    );
}

// =================================================================================================
// Detours (`OnFullRefresh`, `OnCollectionChanged`, `UIScriptEventMgr::PushEvent`)
// =================================================================================================

/// Detour of `rage::fwuiUIItemCreatorConversion::OnFullRefresh(creator, source_node, target_ui_obj) -> u32`
/// (`0x14100C570`). Injects Mandy natively into Contacts, WhatUp! Conversations, and Mandy's Chatroom.
pub unsafe extern "win64" fn hook_ui_item_creator_full_refresh(
    creator: usize,
    source_node: usize,
    target_ui_obj: usize,
) -> u32 {
    let orig = ORIG_UI_ITEM_CREATOR_FULL_REFRESH.load(Ordering::Acquire);
    let call_orig = || -> u32 {
        if orig == 0 {
            return 1;
        }
        let f: unsafe extern "win64" fn(usize, usize, usize) -> u32 = unsafe { core::mem::transmute(orig) };
        unsafe { f(creator, source_node, target_ui_obj) }
    };

    let Some((root_hash, prop_hash, prop2_hash, path_len)) = (unsafe { read_node_path(source_node) }) else {
        if is_cellphone_active() && LOGGED_PHONE_REFRESHES.load(Ordering::Relaxed) < 60 {
            LOGGED_PHONE_REFRESHES.fetch_add(1, Ordering::Relaxed);
            tracing::info!(
                "intimacy/phone: OnFullRefresh (no node path) creator={creator:#x} source={source_node:#x} target={target_ui_obj:#x}"
            );
        }
        return call_orig();
    };
    let b = base();
    if b == 0 {
        return call_orig();
    }

    // Nested `_dynamicContentList` inside `[IntimacyMandyRoot, _msg0..3, _dynamicContentList]` -> insert `BodyText`!
    // MUST run BEFORE `IN_REFRESH_HOOK` check because `CreateAndInsertUIItem` on `_msg{i}`
    // synchronously binds its child `_dynamicContentList` while `IN_REFRESH_HOOK` is true!
    if path_len >= 3
        && root_hash == HASH_ROOT_MANDY
        && prop2_hash == HASH_DYNAMIC_CONTENT_LIST
        && !IN_BODY_HOOK.with(|c| c.get())
    {
        if let Some(msg_idx) = HASH_FIELD_MSGS.iter().position(|&h| h == prop_hash) {
            if let Some(container) = unsafe { query_target_container(b, target_ui_obj) } {
                IN_BODY_HOOK.with(|c| c.set(true));
                unsafe {
                    clear_ui_items(b, creator, container);
                    let tpl_body = pick_template_hash(creator, HASH_TPL_BODYTEXT_CI, HASH_TPL_BODYTEXT_CS);
                    insert_native_ui_item(b, creator, container, HASH_FIELD_BODIES[msg_idx], tpl_body, 0);
                }
                IN_BODY_HOOK.with(|c| c.set(false));
                return 2;
            }
        }
    }

    if IN_REFRESH_HOOK.with(|c| c.get()) {
        return call_orig();
    }

    let exposed = should_expose_mandy();
    let is_target_phone_root = root_hash == HASH_UI_CONTACTS_APP || root_hash == HASH_UI_TEXT_MESSENGER_APP;
    if (is_target_phone_root || is_cellphone_active())
        && LOGGED_PHONE_REFRESHES.load(Ordering::Relaxed) < 60
    {
        LOGGED_PHONE_REFRESHES.fetch_add(1, Ordering::Relaxed);
        tracing::info!(
            "intimacy/phone: OnFullRefresh -> root={root_hash:#010x} prop={prop_hash:#010x} len={path_len} exposed={exposed} chat_open={} pending_trans={:#010x}",
            MANDY_CHAT_OPEN.load(Ordering::Acquire),
            PENDING_TRANSITION_HASH.load(Ordering::Acquire),
        );
    }

    // Track whether the Contacts screen is active (preserve MANDY_CHAT_OPEN while jumping Contacts -> WhatUp! -> Chatroom)
    if root_hash == HASH_UI_CONTACTS_APP && prop_hash == HASH_CONTACTS_DATA_LIST {
        IN_CONTACTS_SCREEN.store(true, Ordering::Release);
        if PENDING_TRANSITION_HASH.load(Ordering::Acquire) == 0 {
            MANDY_CHAT_OPEN.store(false, Ordering::Release);
        }
    } else if root_hash == HASH_UI_TEXT_MESSENGER_APP && prop_hash == HASH_CONVERSATIONS_DATA_LIST {
        IN_CONTACTS_SCREEN.store(false, Ordering::Release);
        if PENDING_TRANSITION_HASH.load(Ordering::Acquire) != TRANS_TO_TEXT_MESSENGER_CHATROOM
            && PENDING_TRANSITION2_HASH.load(Ordering::Acquire) != TRANS_TO_TEXT_MESSENGER_CHATROOM
        {
            MANDY_CHAT_OPEN.store(false, Ordering::Release);
        }
    }

    // If Mandy's WhatUp! chatroom is open and `_conversationViewDataList` refreshes (either via our
    // redirected `[IntimacyMandyRoot, _chat, _conversationViewDataList]` or vanilla `UiTextMessengerApp`),
    // render Mandy's thread!
    let is_mandy_chat_list = (path_len >= 3
        && root_hash == HASH_ROOT_MANDY
        && prop_hash == HASH_FIELD_CHAT
        && prop2_hash == HASH_CONVERSATION_VIEW_DATA_LIST)
        || (root_hash == HASH_UI_TEXT_MESSENGER_APP && prop_hash == HASH_CONVERSATION_VIEW_DATA_LIST);
    if is_mandy_chat_list
        && MANDY_CHAT_OPEN.load(Ordering::Acquire)
        && (should_expose_mandy() || is_escort_chat_active())
        && ensure_registered_ui_thread()
    {
        if let Some(container) = unsafe { query_target_container(b, target_ui_obj) } {
            IN_REFRESH_HOOK.with(|c| c.set(true));
            unsafe { populate_mandy_chatroom(b, creator, container) };
            IN_REFRESH_HOOK.with(|c| c.set(false));
            PENDING_CHAT_REFRESH.store(false, Ordering::Release);
            return 2;
        }
    }

    // Run vanilla population first so all stock home tiles/contacts/conversations populate cleanly at indices `0..N`
    let ret = call_orig();

    // Inject native Fappages & Pester tiles at the end of Jason's phone home screen (`UiHomeScreenApp._homeScreenDynamicAppList`)
    if root_hash == crate::fappages::HASH_UI_HOMESCREEN_APP
        && prop_hash == crate::fappages::HASH_HOMESCREEN_DYNAMIC_APP_LIST
    {
        if let Some(container) = unsafe { query_target_container(b, target_ui_obj) } {
            IN_REFRESH_HOOK.with(|c| c.set(true));
            unsafe {
                crate::fappages::inject_homescreen_tile(b, creator, container);
                crate::pester::inject_homescreen_tile(b, creator, container);
            }
            IN_REFRESH_HOOK.with(|c| c.set(false));
        }
        return ret;
    }

    let expose_mandy = should_expose_mandy();
    let expose_lucia = should_expose_lucia_contacts();
    if (!expose_mandy && !expose_lucia) || !ensure_registered_ui_thread() {
        return ret;
    }

    // Append Mandy (Jason) or 6 Story Males (Lucia) at the end of `UiContactsApp._contactsDataList`
    if root_hash == HASH_UI_CONTACTS_APP && prop_hash == HASH_CONTACTS_DATA_LIST {
        let sw = get_ui_datamodel_mgr(b).and_then(|m| find_root_in_swisstable_readonly(m, HASH_ROOT_MANDY));
        if let Some(container) = unsafe { query_target_container(b, target_ui_obj) } {
            let count_before = unsafe { rd::<u32>(container + 0x16C).unwrap_or(0) };
            IN_REFRESH_HOOK.with(|c| c.set(true));
            unsafe {
                if expose_lucia {
                    for i in 0..STORY_MALE_COUNT {
                        insert_native_ui_item(
                            b,
                            creator,
                            container,
                            HASH_FIELD_STORY_CONTACTS[i],
                            0,
                            count_before + i as u32,
                        );
                    }
                } else {
                    insert_native_ui_item(b, creator, container, HASH_FIELD_CONTACT, 0, count_before);
                }
            }
            IN_REFRESH_HOOK.with(|c| c.set(false));
            let count_after = unsafe { rd::<u32>(container + 0x16C).unwrap_or(0) };
            tracing::info!(
                "intimacy/phone: injected {} into native Contacts list (count {count_before} -> {count_after}, swiss={sw:?})",
                if expose_lucia { "6 Lucia story males" } else { "Mandy" }
            );
        } else {
            tracing::warn!("intimacy/phone: Contacts OnFullRefresh matched, but query_target_container returned None");
        }
    }
    // Append Mandy (Jason) or 6 Story Males (Lucia) at the end of `UiTextMessengerApp._conversationsDataList`
    else if root_hash == HASH_UI_TEXT_MESSENGER_APP && prop_hash == HASH_CONVERSATIONS_DATA_LIST {
        let sw = get_ui_datamodel_mgr(b).and_then(|m| find_root_in_swisstable_readonly(m, HASH_ROOT_MANDY));
        if let Some(container) = unsafe { query_target_container(b, target_ui_obj) } {
            let count_before = unsafe { rd::<u32>(container + 0x16C).unwrap_or(0) };
            IN_REFRESH_HOOK.with(|c| c.set(true));
            unsafe {
                if expose_lucia {
                    for i in 0..STORY_MALE_COUNT {
                        insert_native_ui_item(
                            b,
                            creator,
                            container,
                            HASH_FIELD_STORY_CONVS[i],
                            0,
                            count_before + i as u32,
                        );
                    }
                } else {
                    insert_native_ui_item(b, creator, container, HASH_FIELD_CONV, 0, count_before);
                }
            }
            IN_REFRESH_HOOK.with(|c| c.set(false));
            let count_after = unsafe { rd::<u32>(container + 0x16C).unwrap_or(0) };
            tracing::info!(
                "intimacy/phone: injected {} into native WhatUp! conversation list (count {count_before} -> {count_after}, swiss={sw:?})",
                if expose_lucia { "6 Lucia story males" } else { "Mandy" }
            );
        } else {
            tracing::warn!("intimacy/phone: WhatUp! OnFullRefresh matched, but query_target_container returned None");
        }
    }

    ret
}

/// Read-only diagnostic probe detour of `rage::fwuiObjectDataTemplateConversion::OnFullRefresh` (`0x14100CF90`).
/// Logs vanilla vs Mandy item template bindings when the phone is active so we see exact vtables, paths, and return codes.
pub unsafe extern "win64" fn hook_ui_obj_template_full_refresh(
    conv: usize,
    source_node: usize,
    target_ui_obj: usize,
) -> u32 {
    let orig = ORIG_UI_OBJ_TEMPLATE_FULL_REFRESH.load(Ordering::Acquire);
    if orig == 0 {
        return 1;
    }
    let f: unsafe extern "win64" fn(usize, usize, usize) -> u32 = unsafe { core::mem::transmute(orig) };
    let ret = unsafe { f(conv, source_node, target_ui_obj) };

    if should_expose_mandy() && is_cellphone_active() && LOGGED_OBJ_TEMPLATE_REFRESHES.load(Ordering::Relaxed) < 40 {
        let b = base();
        if b != 0 && is_valid_ptr(source_node) {
            let vt = unsafe { rd::<usize>(source_node).unwrap_or(0) };
            let vt_rva = vt.saturating_sub(b);
            let tpl_count = unsafe { rd::<u32>(conv + 0x14).unwrap_or(0) };
            let path = unsafe { read_node_path(source_node) };
            if let Some((h0, h1, _, len)) = path {
                let is_phone = h0 == HASH_UI_CONTACTS_APP
                    || h0 == HASH_UI_TEXT_MESSENGER_APP
                    || h0 == HASH_ROOT_MANDY
                    || vt_rva == 0x061A_B1B0
                    || vt_rva == 0x061A_B3E0;
                if is_phone {
                    LOGGED_OBJ_TEMPLATE_REFRESHES.fetch_add(1, Ordering::Relaxed);
                    tracing::info!(
                        "intimacy/phone: ObjTemplate::OnFullRefresh -> vt_rva={vt_rva:#010x} path=({h0:#010x}, {h1:#010x}, len={len}) tpl_cnt={tpl_count} ret={ret}"
                    );
                }
            } else if vt_rva == 0x061A_B3E0 || vt_rva == 0x061A_B1B0 {
                LOGGED_OBJ_TEMPLATE_REFRESHES.fetch_add(1, Ordering::Relaxed);
                let root_h = unsafe { rd::<u32>(source_node + 0x490).unwrap_or(0) };
                tracing::info!(
                    "intimacy/phone: ObjTemplate::OnFullRefresh (ParNode no path) -> vt_rva={vt_rva:#010x} root={root_h:#010x} tpl_cnt={tpl_count} ret={ret}"
                );
            }
        }
    }
    ret
}

/// Detour of `rage::fwuiUIItemCreatorConversion::OnCollectionChanged` (`0x141B0F490`).
/// Prevents vanilla WhatUp! script updates from clobbering Mandy's open chatroom.
pub unsafe extern "win64" fn hook_ui_item_creator_coll_changed(
    creator: usize,
    source_node: usize,
    target_ui_obj: usize,
    change_event: usize,
) -> u32 {
    if MANDY_CHAT_OPEN.load(Ordering::Acquire) {
        if let Some((root_hash, prop_hash, prop2_hash, path_len)) = unsafe { read_node_path(source_node) } {
            if (root_hash == HASH_UI_TEXT_MESSENGER_APP && prop_hash == HASH_CONVERSATION_VIEW_DATA_LIST)
                || (path_len >= 3
                    && root_hash == HASH_ROOT_MANDY
                    && prop_hash == HASH_FIELD_CHAT
                    && prop2_hash == HASH_CONVERSATION_VIEW_DATA_LIST)
            {
                return 2;
            }
        }
    }
    let orig = ORIG_UI_ITEM_CREATOR_COLL_CHANGED.load(Ordering::Acquire);
    if orig == 0 {
        return 1;
    }
    let f: unsafe extern "win64" fn(usize, usize, usize, usize) -> u32 = unsafe { core::mem::transmute(orig) };
    unsafe { f(creator, source_node, target_ui_obj, change_event) }
}

#[inline]
fn is_cellphone_channel(channel_hash: u32) -> bool {
    channel_hash == CHANNEL_CELLPHONE_CI || channel_hash == CHANNEL_CELLPHONE_CS
}

#[inline]
fn is_accept_or_open_event(event_hash: u32) -> bool {
    matches!(
        event_hash,
        EV_ACCEPT_CI | EV_ACCEPT_CS | EV_OPEN_WHATUP_CI | EV_OPEN_WHATUP_CS | EV_CALL_CI | EV_CALL_CS
    )
}

#[inline]
fn is_exit_event(event_hash: u32) -> bool {
    matches!(
        event_hash,
        EV_EXIT_CI | EV_EXIT_CS | EV_TEMP_EXIT_CI | EV_TEMP_EXIT_CS
    )
}

/// Pure decision helper (unit-tested offline) for `CELLPHONE` `UIScriptEvent` routing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PhoneEventAction {
    PassThrough,
    OpenMandyChat,
    OpenStoryMaleChat(usize),
    SendMandyInvite,
    ExitMandyChatPassThrough,
}

#[inline]
fn is_custom_contact_obj_id(obj_id: u32) -> bool {
    obj_id == MANDY_OBJ_ID || story_male_index_from_obj_id(obj_id).is_some()
}

fn classify_cellphone_event(
    event_hash: u32,
    hash_param: u32,
    last_focused: u32,
    mandy_chat_open: bool,
    exposed: bool,
) -> (PhoneEventAction, Option<u32>) {
    if !exposed {
        return (PhoneEventAction::PassThrough, None);
    }

    // 1. Focus tracking (`uiFocusedScriptEventBehavior` -> `ev[0] == 0x9847_50E7`, `ev[2] == HashParameter`).
    //    Never clear `last_focused` on `ITEM_UNFOCUSED` or screen hotkey events (`ACCEPT`/`EXIT`).
    if event_hash == EV_TYPE_ITEM_FOCUSED {
        if is_custom_contact_obj_id(hash_param) || hash_param == MANDY_RESP_INVITE_UID {
            return (PhoneEventAction::PassThrough, Some(hash_param));
        }
        if hash_param != 0 && !is_accept_or_open_event(hash_param) && !is_exit_event(hash_param) {
            return (PhoneEventAction::PassThrough, Some(0));
        }
        return (PhoneEventAction::PassThrough, None);
    }
    if event_hash == EV_TYPE_ITEM_UNFOCUSED {
        return (PhoneEventAction::PassThrough, None);
    }

    // 2. Back / Exit from Mandy's / companion chatroom (`ev[2]` or `ev[0]` matches `EXIT` / `TEMP_EXIT_SCREEN`).
    if mandy_chat_open && (is_exit_event(hash_param) || is_exit_event(event_hash)) {
        return (PhoneEventAction::ExitMandyChatPassThrough, Some(0));
    }

    // 3. Direct item select (`list_item_contact` -> `ev[0] == ITEM_SELECTED 0xB841_988C`, `ev[2] == _objectId`).
    if event_hash == EV_TYPE_ITEM_SELECTED {
        let target = if hash_param != 0 && !is_accept_or_open_event(hash_param) {
            hash_param
        } else {
            last_focused
        };
        if mandy_chat_open && target == MANDY_RESP_INVITE_UID {
            return (PhoneEventAction::SendMandyInvite, None);
        }
        if !mandy_chat_open {
            if target == MANDY_OBJ_ID {
                return (PhoneEventAction::OpenMandyChat, None);
            }
            if let Some(idx) = story_male_index_from_obj_id(target) {
                return (PhoneEventAction::OpenStoryMaleChat(idx), None);
            }
        }
        return (PhoneEventAction::PassThrough, None);
    }

    // 4. Screen-level Accept / Open WhatUp / Call hotkey (`text_messenger_main`, `text_messenger_chatroom`,
    //    Contacts action sheet -> `ev[0] == HOTKEY 0x4A86_5EDE`, `ev[2] == ACCEPT / OPEN_WHATUP / CALL`).
    if is_accept_or_open_event(hash_param) || is_accept_or_open_event(event_hash) {
        let target = if is_custom_contact_obj_id(hash_param) || hash_param == MANDY_RESP_INVITE_UID {
            hash_param
        } else {
            last_focused
        };
        if mandy_chat_open && target == MANDY_RESP_INVITE_UID {
            return (PhoneEventAction::SendMandyInvite, None);
        }
        if !mandy_chat_open {
            if target == MANDY_OBJ_ID {
                return (PhoneEventAction::OpenMandyChat, None);
            }
            if let Some(idx) = story_male_index_from_obj_id(target) {
                return (PhoneEventAction::OpenStoryMaleChat(idx), None);
            }
        }
    }

    (PhoneEventAction::PassThrough, None)
}

/// Detour of `UIScriptEventMgr::PushEvent(mgr, channel_hash, event_ptr)` (`0x141B96760`).
/// Chains cleanly with `wardrobe.rs` (`FF 25` detour chaining) and handles native KB+M / Controller
/// selection of Mandy in Contacts & WhatUp! without touching any vanilla or wardrobe events.
pub unsafe extern "win64" fn hook_ui_script_event_push(
    mgr: usize,
    channel_hash: u32,
    event_ptr: usize,
) {
    let orig = ORIG_UI_SCRIPT_EVENT_PUSH.load(Ordering::Acquire);
    let call_orig = || {
        if orig != 0 {
            let f: unsafe extern "win64" fn(usize, u32, usize) = unsafe { core::mem::transmute(orig) };
            unsafe { f(mgr, channel_hash, event_ptr) };
        }
    };

    if IN_EVENT_HOOK.with(|c| c.get()) || !is_cellphone_channel(channel_hash) || !is_valid_ptr(event_ptr) {
        call_orig();
        return;
    }

    let Some(ev) = (unsafe { rd::<UiScriptEvent>(event_ptr) }) else {
        call_orig();
        return;
    };

    // Route home screen Fappages & Pester tile + app events cleanly before Mandy's classifier.
    let chat_open = MANDY_CHAT_OPEN.load(Ordering::Acquire);
    if !chat_open || crate::fappages::is_open() || crate::pester::is_open() {
        IN_EVENT_HOOK.with(|c| c.set(true));
        let handled = crate::fappages::handle_cellphone_event(ev.event_hash, ev.hash_param)
            || crate::pester::handle_cellphone_event(ev.event_hash, ev.hash_param);
        IN_EVENT_HOOK.with(|c| c.set(false));
        if handled {
            return;
        }
    }

    let last_focused = LAST_FOCUSED_OBJ_ID.load(Ordering::Acquire);
    let exposed_for_chat =
        should_expose_mandy() || should_expose_lucia_contacts() || (chat_open && is_escort_chat_active());
    let (action, new_focus) = classify_cellphone_event(
        ev.event_hash,
        ev.hash_param,
        last_focused,
        chat_open,
        exposed_for_chat,
    );
    if let Some(f) = new_focus {
        LAST_FOCUSED_OBJ_ID.store(f, Ordering::Release);
    }

    let logged = LOGGED_PHONE_EVENTS.load(Ordering::Relaxed);
    if logged < 60 && (should_expose_mandy() || should_expose_lucia_contacts()) {
        LOGGED_PHONE_EVENTS.fetch_add(1, Ordering::Relaxed);
        tracing::info!(
            "intimacy/phone: CELLPHONE event ch={channel_hash:#010x} ev={:#010x} int={} hash={:#010x} ctx={:#010x} focus={last_focused:#010x} chat_open={chat_open} -> {action:?}",
            ev.event_hash,
            ev.int_param,
            ev.hash_param,
            ev.data_context_handle,
        );
    }

    match action {
        PhoneEventAction::PassThrough => call_orig(),
        PhoneEventAction::ExitMandyChatPassThrough => {
            MANDY_CHAT_OPEN.store(false, Ordering::Release);
            PENDING_CHAT_REFRESH.store(false, Ordering::Release);
            PENDING_TRANSITION_HASH.store(0, Ordering::Release);
            PENDING_TRANSITION2_HASH.store(0, Ordering::Release);
            LAST_FOCUSED_OBJ_ID.store(0, Ordering::Release);
            let was_escort = ACTIVE_ESCORT_IDX.swap(-1, Ordering::AcqRel) >= 0;
            if was_escort {
                restore_mandy_chat_identity();
            }
            let from_contacts = ENTERED_CHAT_FROM_CONTACTS.swap(false, Ordering::AcqRel);
            let back_trans = if from_contacts {
                TRANS_TO_APP_CONTACTS
            } else {
                TRANS_TO_TEXT_MESSENGER_MAIN
            };
            let ok = request_cellphone_transition(back_trans);
            tracing::info!(
                "intimacy/phone: exited WhatUp! chatroom (was_escort={was_escort}) -> back transition {back_trans:#010x} (from_contacts={from_contacts}, ok={ok})"
            );
        }
        PhoneEventAction::OpenMandyChat => {
            IN_EVENT_HOOK.with(|c| c.set(true));
            ACTIVE_ESCORT_IDX.store(-1, Ordering::Release);
            restore_mandy_chat_identity();
            let state = ChatState::from_u8(CHAT_STATE.load(Ordering::Acquire));
            let from_contacts = IN_CONTACTS_SCREEN.load(Ordering::Acquire);
            ENTERED_CHAT_FROM_CONTACTS.store(from_contacts, Ordering::Release);
            MANDY_CHAT_OPEN.store(true, Ordering::Release);
            if state != ChatState::MandyTyping {
                LAST_FOCUSED_OBJ_ID.store(MANDY_RESP_INVITE_UID, Ordering::Release);
            }
            unsafe {
                let root = &mut *ROOT_DATA.get();
                root.contact.new_contact_visible = 0;
                root.conv.has_unread = 0;
            }
            sync_chat_header_props(state == ChatState::MandyTyping, state != ChatState::MandyTyping);
            if from_contacts {
                let ok = request_cellphone_transition(TRANS_TO_APP_TEXT_MESSENGER);
                PENDING_TRANSITION_AT_MS.store(crate::now_ms().saturating_add(160), Ordering::Release);
                PENDING_TRANSITION_HASH.store(TRANS_TO_TEXT_MESSENGER_CHATROOM, Ordering::Release);
                tracing::info!(
                    "intimacy/phone: Mandy selected in Contacts -> transitioning to WhatUp! chatroom (step1_ok={ok})"
                );
            } else {
                let ok = request_cellphone_transition(TRANS_TO_TEXT_MESSENGER_CHATROOM);
                tracing::info!(
                    "intimacy/phone: Mandy selected in WhatUp! -> opening native chatroom (ok={ok})"
                );
            }
            IN_EVENT_HOOK.with(|c| c.set(false));
        }
        PhoneEventAction::OpenStoryMaleChat(idx) => {
            IN_EVENT_HOOK.with(|c| c.set(true));
            let from_contacts = IN_CONTACTS_SCREEN.load(Ordering::Acquire);
            open_story_male_chat(idx, from_contacts);
            IN_EVENT_HOOK.with(|c| c.set(false));
        }
        PhoneEventAction::SendMandyInvite => {
            if ChatState::from_u8(CHAT_STATE.load(Ordering::Acquire)) == ChatState::MandyTyping {
                return;
            }
            let now = crate::now_ms();
            // Snapshot the active escort index BEFORE the 1.5 s typing timer so backing out of
            // WhatUp! (which clears `ACTIVE_ESCORT_IDX = -1`) still dispatches the texted escort
            // instead of falling back to Mandy.
            TYPING_ESCORT_IDX.store(ACTIVE_ESCORT_IDX.load(Ordering::Acquire), Ordering::Release);
            TYPING_DONE_AT_MS.store(now.saturating_add(1500), Ordering::Release);
            CHAT_STATE.store(ChatState::MandyTyping as u8, Ordering::Release);
            // Defer DataModel notifications to main-thread `tick()` so `NotifyPropertyChanged` takes
            // `ui_mgr`'s thread-safe deferred queue (`0x140787ABD`) instead of synchronously calling
            // `ClearUIItems` while the input handler is still on the UI thread stack!
            PENDING_CHAT_REFRESH.store(true, Ordering::Release);
            tracing::info!("intimacy/phone: Jason sent bootycall text to Mandy -> Mandy typing (1.5s)...");
        }
    }
}

// =================================================================================================
// Per-frame main-thread tick (unlock polling, deferred transitions, 1.5s typing -> Text_Alert reply)
// =================================================================================================

/// Called once per frame from `lib.rs` on the main/camera thread.
pub fn tick() {
    if !enabled() || !crate::is_enabled() {
        return;
    }
    let now = crate::now_ms();

    // 1. Refresh native unlock & mission guards every 500 ms
    let last_poll = LAST_UNLOCK_POLL_MS.load(Ordering::Relaxed);
    if now.saturating_sub(last_poll) >= 500 {
        LAST_UNLOCK_POLL_MS.store(now, Ordering::Relaxed);
        let player_ped = local_player_ped().filter(|&p| is_ped_live(p));
        if let Some(ped) = player_ped {
            let pipework_done = is_pipework_completed();
            let prev_pipework = LAST_PIPEWORK_DONE.swap(pipework_done, Ordering::AcqRel);
            if !pipework_done && prev_pipework {
                reset_chat_for_save_switch();
                tracing::info!("intimacy/phone: pre-Pipework save detected -> reset Mandy chat state");
            }
            let jason_active = is_jason_ped(ped);
            let lucia_active = is_lucia_ped(ped);
            let on_mission = is_on_mission();
            let unlocked = pipework_done && jason_active && !on_mission;
            let lucia_unlocked = lucia_active && !on_mission;
            let prev = UNLOCKED_CACHED.swap(unlocked, Ordering::AcqRel);
            let prev_lucia = LUCIA_UNLOCKED_CACHED.swap(lucia_unlocked, Ordering::AcqRel);
            let gate_sig = ((pipework_done as u64) << 5)
                | ((jason_active as u64) << 4)
                | ((lucia_active as u64) << 3)
                | ((on_mission as u64) << 2)
                | ((unlocked as u64) << 1)
                | (lucia_unlocked as u64);
            if LAST_GATE_SIG.swap(gate_sig, Ordering::AcqRel) != gate_sig {
                tracing::info!(
                    "intimacy/phone: gate state -> jason_unlocked={unlocked} lucia_unlocked={lucia_unlocked} (pipework_done={pipework_done}, jason={jason_active}, lucia={lucia_active}, on_mission={on_mission})"
                );
            }
            if prev != unlocked || prev_lucia != lucia_unlocked {
                if (!unlocked && prev) || (!lucia_unlocked && prev_lucia) {
                    MANDY_CHAT_OPEN.store(false, Ordering::Release);
                    if ACTIVE_ESCORT_IDX.swap(-1, Ordering::AcqRel) >= 0 {
                        restore_mandy_chat_identity();
                    }
                    TYPING_DONE_AT_MS.store(0, Ordering::Release);
                    TYPING_ESCORT_IDX.store(-1, Ordering::Release);
                    LAST_FOCUSED_OBJ_ID.store(0, Ordering::Release);
                }
            }
            if let Some(snap) = probe_mission_candidates() {
                if let Ok(mut last) = LAST_MISSION_PROBE.lock() {
                    if *last != Some(snap) {
                        *last = Some(snap);
                        tracing::info!(
                            "intimacy/phone: mission_probe prog(+0c={:#x}, +10={:#x}, +14={:#x}, +18={:#x}, +64={:#010x}, +68={:#010x}, +78={:#x}, +258={}, +288={}, +2b8={}, +2d0={}, +3d0={}) misc(a8={}, a9={}, aa={})",
                            snap.prog_0c,
                            snap.prog_10,
                            snap.prog_14,
                            snap.prog_18,
                            snap.prog_64,
                            snap.prog_68,
                            snap.prog_78,
                            snap.prog_258,
                            snap.prog_288,
                            snap.prog_2b8,
                            snap.prog_2d0,
                            snap.prog_3d0,
                            snap.misc_a8,
                            snap.misc_a9,
                            snap.misc_aa,
                        );
                    }
                }
            }
            if !unlocked && prev && !is_escort_chat_active() {
                MANDY_CHAT_OPEN.store(false, Ordering::Release);
            }
        } else {
            // World teardown / save load: immediately gate contacts off and drop pending UI actions.
            let was_j = UNLOCKED_CACHED.swap(false, Ordering::AcqRel);
            let was_l = LUCIA_UNLOCKED_CACHED.swap(false, Ordering::AcqRel);
            if was_j || was_l {
                tracing::info!("intimacy/phone: player ped absent -> gated contacts off during world load");
            }
            MANDY_CHAT_OPEN.store(false, Ordering::Release);
            if ACTIVE_ESCORT_IDX.swap(-1, Ordering::AcqRel) >= 0 {
                restore_mandy_chat_identity();
            }
            ENTERED_CHAT_FROM_CONTACTS.store(false, Ordering::Release);
            LAST_FOCUSED_OBJ_ID.store(0, Ordering::Release);
            PENDING_TRANSITION_HASH.store(0, Ordering::Release);
            PENDING_CHAT_REFRESH.store(false, Ordering::Release);
            TYPING_ESCORT_IDX.store(-1, Ordering::Release);
            TYPING_DONE_AT_MS.store(0, Ordering::Release);
            BOOTYCALL_INVITE_PENDING.store(false, Ordering::Release);
        }
    }

    // 2. Track cellphone active state and reset chatroom cleanly if phone is pocketed
    let phone_active = is_cellphone_active();
    if LAST_CELLPHONE_ACTIVE.swap(phone_active, Ordering::AcqRel) != phone_active {
        tracing::info!("intimacy/phone: is_cellphone_active -> {phone_active}");
    }
    if MANDY_CHAT_OPEN.load(Ordering::Acquire) && !phone_active {
        MANDY_CHAT_OPEN.store(false, Ordering::Release);
        if ACTIVE_ESCORT_IDX.swap(-1, Ordering::AcqRel) >= 0 {
            restore_mandy_chat_identity();
        }
        ENTERED_CHAT_FROM_CONTACTS.store(false, Ordering::Release);
        LAST_FOCUSED_OBJ_ID.store(0, Ordering::Release);
        PENDING_TRANSITION_HASH.store(0, Ordering::Release);
        PENDING_TRANSITION2_HASH.store(0, Ordering::Release);
        PENDING_CHAT_REFRESH.store(false, Ordering::Release);
    }

    // 3. Fire any queued multi-step cellphone transitions (Contacts -> WhatUp! -> Chatroom, or Fappages -> Home -> WhatUp! -> Chatroom)
    let pending_trans = PENDING_TRANSITION_HASH.load(Ordering::Acquire);
    if pending_trans != 0 && now >= PENDING_TRANSITION_AT_MS.load(Ordering::Acquire) {
        if PENDING_TRANSITION_HASH
            .compare_exchange(pending_trans, 0, Ordering::AcqRel, Ordering::Relaxed)
            .is_ok()
        {
            if pending_trans == TRANS_TO_TEXT_MESSENGER_CHATROOM {
                LAST_FOCUSED_OBJ_ID.store(MANDY_RESP_INVITE_UID, Ordering::Release);
            }
            let ok = request_cellphone_transition(pending_trans);
            let next_step = PENDING_TRANSITION2_HASH.swap(0, Ordering::AcqRel);
            if next_step != 0 {
                PENDING_TRANSITION_AT_MS.store(now.saturating_add(220), Ordering::Release);
                PENDING_TRANSITION_HASH.store(next_step, Ordering::Release);
            }
            tracing::info!(
                "intimacy/phone: fired deferred cellphone transition {pending_trans:#010x} (ok={ok}, next={next_step:#010x})"
            );
        }
    }

    // 4. Advance 1.5s "Typing..." delay -> post reply + native `Text_Alert` chime & queue companion!
    if ChatState::from_u8(CHAT_STATE.load(Ordering::Acquire)) == ChatState::MandyTyping {
        let done_at = TYPING_DONE_AT_MS.load(Ordering::Acquire);
        if done_at != 0 && now >= done_at {
            CHAT_STATE.store(ChatState::InviteAccepted as u8, Ordering::Release);
            TYPING_DONE_AT_MS.store(0, Ordering::Release);
            let snapped_idx = TYPING_ESCORT_IDX.swap(-1, Ordering::AcqRel);
            let escort_idx = if snapped_idx >= 0 {
                snapped_idx
            } else {
                ACTIVE_ESCORT_IDX.load(Ordering::Acquire)
            };
            if let Some(partner) = active_partner_info(escort_idx) {
                if let Ok(mut slot) = PENDING_COMPANION_INVITE.lock() {
                    *slot = Some(partner.companion_spec);
                }
                let near_crib = local_player_ped()
                    .and_then(crate::rva::entity_world_pos)
                    .is_some_and(|p| crate::bootycall::select_spawn_mode_live(p) == crate::bootycall::SpawnMode::WalkUpAtJasonsCrib);
                let reply_cstr = if near_crib { partner.chat_reply_crib_cstr } else { partner.chat_reply_spot_cstr };
                bbc_mods::pause_entries::set_label(TXT_ESCORT_REPLY, Some(reply_cstr));
                unsafe {
                    let root = &mut *ROOT_DATA.get();
                    root.bodies[2].primary_text = TXT_ESCORT_REPLY;
                    root.bodies[2].primary_raw_text = reply_cstr.as_ptr();
                }
                play_text_alert_sound();
                sync_chat_header_props(false, true);
                notify_datamodel_property(&[HASH_ROOT_MANDY, HASH_FIELD_BODIES[2], HASH_PRIMARY_TEXT]);
                notify_datamodel_property(&[HASH_ROOT_MANDY, HASH_FIELD_BODIES[2], HASH_PRIMARY_RAW_TEXT]);
                if MANDY_CHAT_OPEN.load(Ordering::Acquire) {
                    LAST_FOCUSED_OBJ_ID.store(MANDY_RESP_INVITE_UID, Ordering::Release);
                    PENDING_CHAT_REFRESH.store(true, Ordering::Release);
                    notify_datamodel_property(&[HASH_ROOT_MANDY, HASH_FIELD_CHAT, HASH_CONVERSATION_VIEW_DATA_LIST]);
                }
                tracing::info!(
                    "intimacy/phone: partner '{}' replied (Text_Alert played, companion queued, rate=${})!",
                    partner.display_name,
                    partner.companion_spec.rate_usd
                );
            } else {
                BOOTYCALL_INVITE_PENDING.store(true, Ordering::Release);
                if let Ok(mut slot) = PENDING_COMPANION_INVITE.lock() {
                    *slot = Some(crate::bootycall::CompanionSpec::mandy());
                }
                unsafe {
                    let root = &mut *ROOT_DATA.get();
                    root.conv.body_label = TXT_PREVIEW_INVITED;
                    root.conv.body_raw_text = RAW_PREVIEW_INVITED.as_ptr();
                    root.conv.has_unread = u8::from(!MANDY_CHAT_OPEN.load(Ordering::Acquire));
                    root.bodies[2].primary_text = TXT_MSG_MANDY_REPLY;
                    root.bodies[2].primary_raw_text = RAW_MSG_MANDY_REPLY.as_ptr();
                }
                play_text_alert_sound();
                sync_chat_header_props(false, true);
                notify_datamodel_property(&[HASH_ROOT_MANDY, HASH_FIELD_BODIES[2], HASH_PRIMARY_TEXT]);
                notify_datamodel_property(&[HASH_ROOT_MANDY, HASH_FIELD_BODIES[2], HASH_PRIMARY_RAW_TEXT]);
                notify_datamodel_property(&[HASH_ROOT_MANDY, HASH_FIELD_CONV, HASH_BODY_LABEL]);
                notify_datamodel_property(&[HASH_ROOT_MANDY, HASH_FIELD_CONV, HASH_BODY_RAW_TEXT]);
                if MANDY_CHAT_OPEN.load(Ordering::Acquire) {
                    LAST_FOCUSED_OBJ_ID.store(MANDY_RESP_INVITE_UID, Ordering::Release);
                    PENDING_CHAT_REFRESH.store(true, Ordering::Release);
                    notify_datamodel_property(&[HASH_ROOT_MANDY, HASH_FIELD_CHAT, HASH_CONVERSATION_VIEW_DATA_LIST]);
                }
                tracing::info!(
                    "intimacy/phone: Mandy replied (Text_Alert played, BOOTYCALL_INVITE_PENDING=true)!"
                );
            }
        }
    }

    // 5. Flush any deferred chatroom refresh from main thread (`tid != ui_owner_tid`), so
    //    `NotifyPropertyChanged` safely enqueues onto the UI thread's next pump without re-entrancy.
    if PENDING_CHAT_REFRESH.swap(false, Ordering::AcqRel) && MANDY_CHAT_OPEN.load(Ordering::Acquire) {
        let state = ChatState::from_u8(CHAT_STATE.load(Ordering::Acquire));
        sync_chat_header_props(state == ChatState::MandyTyping, state != ChatState::MandyTyping);
        notify_datamodel_property(&[HASH_ROOT_MANDY, HASH_FIELD_CHAT, HASH_CONVERSATION_VIEW_DATA_LIST]);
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
    fn phone_datamodel_hashes_match_verified_names() {
        assert_eq!(HASH_UI_CONTACTS_APP, joaat_cs("UiContactsApp"));
        assert_eq!(HASH_CONTACTS_DATA_LIST, joaat_cs("_contactsDataList"));
        assert_eq!(HASH_UI_TEXT_MESSENGER_APP, joaat_cs("UiTextMessengerApp"));
        assert_eq!(HASH_CONVERSATIONS_DATA_LIST, joaat_cs("_conversationsDataList"));
        assert_eq!(HASH_CONVERSATION_VIEW_DATA_LIST, joaat_cs("_conversationViewDataList"));
        assert_eq!(HASH_CONVERSATION_VIEW_IS_TYPING, joaat_cs("_conversationViewIsTyping"));
        assert_eq!(HASH_GROUP_MEMBER_COUNT, joaat_cs("_groupMemberCount"));
        assert_eq!(HASH_ACCEPT_PROMPT_LABEL, joaat_cs("_acceptPromptLabel"));
        assert_eq!(HASH_ACCEPT_PROMPT_VISIBILITY, joaat_cs("_acceptPromptVisibility"));
        assert_eq!(HASH_BACK_PROMPT_LABEL, joaat_cs("_backPromptLabel"));
        assert_eq!(HASH_ENABLE_INPUTS, joaat_cs("_enableInputs"));
        assert_eq!(HASH_OBJECT_ID, joaat_cs("_objectId"));
        assert_eq!(HASH_CONTACT_NAME_LABEL, joaat_cs("_contactNameLabel"));
        assert_eq!(HASH_CONTACT_ICON_TEX_ID, joaat_cs("_contactIconTiledTextureId"));
        assert_eq!(HASH_NEW_CONTACT_VISIBLE, joaat_cs("_newContactVisible"));
        assert_eq!(HASH_HAS_UNREAD_MESSAGES, joaat_cs("_hasUnreadMessages"));
        assert_eq!(HASH_ICON_TILED_TEX_ID, joaat_cs("_iconTiledTextureId"));
        assert_eq!(HASH_HEADER_LABEL, joaat_cs("_headerLabel"));
        assert_eq!(HASH_BODY_LABEL, joaat_cs("_bodyLabel"));
        assert_eq!(HASH_UID, joaat_cs("_uId"));
        assert_eq!(HASH_DYNAMIC_CONTENT_LIST, joaat_cs("_dynamicContentList"));
        assert_eq!(HASH_PRIMARY_TEXT, joaat_cs("_primaryText"));
        assert_eq!(HASH_RESPONSE_TEXT, joaat_cs("_responseText"));
        assert_eq!(HASH_TPL_INCOMING_CS, joaat_cs("IncomingMessage"));
        assert_eq!(HASH_TPL_INCOMING_CI, joaat_ci("IncomingMessage"));
        assert_eq!(HASH_TPL_OUTGOING_CS, joaat_cs("OutgoingMessage"));
        assert_eq!(HASH_TPL_OUTGOING_CI, joaat_ci("OutgoingMessage"));
        assert_eq!(HASH_TPL_RESPONSE_CS, joaat_cs("Response"));
        assert_eq!(HASH_TPL_RESPONSE_CI, joaat_ci("Response"));
        assert_eq!(HASH_TPL_BODYTEXT_CS, joaat_cs("BodyText"));
        assert_eq!(HASH_TPL_BODYTEXT_CI, joaat_ci("BodyText"));
        assert_eq!(HASH_ROOT_MANDY, joaat_cs("IntimacyMandyRoot"));
        assert_eq!(HASH_STRUCT_MANDY_CONTACT, joaat_cs("IntimacyMandyContact"));
        assert_eq!(HASH_STRUCT_MANDY_CONV, joaat_cs("IntimacyMandyConv"));
        assert_eq!(HASH_STRUCT_MANDY_CHAT, joaat_cs("IntimacyMandyChat"));
        assert_eq!(HASH_STRUCT_MANDY_RESP, joaat_cs("IntimacyMandyResp0"));
        assert_eq!(HASH_FIELD_CONTACT, joaat_cs("_contact"));
        assert_eq!(HASH_FIELD_CONV, joaat_cs("_conv"));
        assert_eq!(HASH_FIELD_CHAT, joaat_cs("_chat"));
        assert_eq!(HASH_FIELD_MSGS[0], joaat_cs("_msg0"));
        assert_eq!(HASH_FIELD_MSGS[1], joaat_cs("_msg1"));
        assert_eq!(HASH_FIELD_MSGS[2], joaat_cs("_msg2"));
        assert_eq!(HASH_FIELD_MSGS[3], joaat_cs("_msg3"));
        assert_eq!(HASH_FIELD_BODIES[0], joaat_cs("_body0"));
        assert_eq!(HASH_FIELD_BODIES[1], joaat_cs("_body1"));
        assert_eq!(HASH_FIELD_BODIES[2], joaat_cs("_body2"));
        assert_eq!(HASH_FIELD_BODIES[3], joaat_cs("_body3"));
        assert_eq!(HASH_FIELD_RESP0, joaat_cs("_resp0"));
        assert_eq!(TRANS_TO_APP_CONTACTS, joaat_ci("to_app_contacts"));
        assert_eq!(TRANS_TO_APP_TEXT_MESSENGER, joaat_ci("to_app_text_messenger"));
        assert_eq!(TRANS_TO_TEXT_MESSENGER_MAIN, joaat_ci("to_text_messenger_main"));
        assert_eq!(TRANS_TO_TEXT_MESSENGER_CHATROOM, joaat_ci("to_text_messenger_chatroom"));
        assert!(is_mandy_chatroom_prop(HASH_HEADER_LABEL));
        assert!(is_mandy_chatroom_prop(HASH_CONVERSATION_VIEW_IS_TYPING));
        assert!(is_mandy_chatroom_prop(HASH_CONVERSATION_VIEW_DATA_LIST));
        assert!(!is_mandy_chatroom_prop(HASH_CONVERSATIONS_DATA_LIST));
        assert_eq!(crate::rva::MISSION_HASH_PIPEWORK, joaat_ci("com_kbos_neighb"));
    }

    #[test]
    fn cellphone_event_routing_is_isolated_to_mandy() {
        // 1. Focus on Mandy contact/conversation (`ITEM_FOCUSED`, `hash_param = MANDY_OBJ_ID`) -> tracks focus, passes through
        assert_eq!(
            classify_cellphone_event(EV_TYPE_ITEM_FOCUSED, MANDY_OBJ_ID, 0, false, true),
            (PhoneEventAction::PassThrough, Some(MANDY_OBJ_ID))
        );
        // 2. Direct select in Contacts (`ITEM_SELECTED`, `hash_param = MANDY_OBJ_ID`) -> opens Mandy chat
        assert_eq!(
            classify_cellphone_event(EV_TYPE_ITEM_SELECTED, MANDY_OBJ_ID, MANDY_OBJ_ID, false, true),
            (PhoneEventAction::OpenMandyChat, None)
        );
        // 3. Screen Accept hotkey in WhatUp! (`EV_TYPE_HOTKEY`, `hash_param = ACCEPT`) while Mandy focused -> opens Mandy chat
        assert_eq!(
            classify_cellphone_event(EV_TYPE_HOTKEY, EV_ACCEPT_CI, MANDY_OBJ_ID, false, true),
            (PhoneEventAction::OpenMandyChat, None)
        );
        // 4. Unfocus event must NOT clobber focus before Accept arrives
        assert_eq!(
            classify_cellphone_event(EV_TYPE_ITEM_UNFOCUSED, MANDY_OBJ_ID, MANDY_OBJ_ID, false, true),
            (PhoneEventAction::PassThrough, None)
        );
        // 5. Focus moves to vanilla contact (`ITEM_FOCUSED`, different hash_param) -> clears focus latch
        assert_eq!(
            classify_cellphone_event(EV_TYPE_ITEM_FOCUSED, 0xAAAA_BBBB, MANDY_OBJ_ID, false, true),
            (PhoneEventAction::PassThrough, Some(0))
        );
        // 6. Accept or ItemSelected on vanilla contact -> completely untouched
        assert_eq!(
            classify_cellphone_event(EV_TYPE_HOTKEY, EV_ACCEPT_CI, 0, false, true),
            (PhoneEventAction::PassThrough, None)
        );
        assert_eq!(
            classify_cellphone_event(EV_TYPE_ITEM_SELECTED, 0xAAAA_BBBB, 0, false, true),
            (PhoneEventAction::PassThrough, None)
        );
        // 7. Inside Mandy chatroom: focus response bubble -> tracks response focus
        assert_eq!(
            classify_cellphone_event(EV_TYPE_ITEM_FOCUSED, MANDY_RESP_INVITE_UID, 0, true, true),
            (PhoneEventAction::PassThrough, Some(MANDY_RESP_INVITE_UID))
        );
        // 8. Inside Mandy chatroom: screen Accept hotkey (`EV_TYPE_HOTKEY`, `hash_param = ACCEPT`) -> sends invite
        assert_eq!(
            classify_cellphone_event(EV_TYPE_HOTKEY, EV_ACCEPT_CI, MANDY_RESP_INVITE_UID, true, true),
            (PhoneEventAction::SendMandyInvite, None)
        );
        // 9. Inside Mandy chatroom: Back hotkey (`EV_TYPE_HOTKEY`, `hash_param = EXIT`) -> exits Mandy chat & passes through
        assert_eq!(
            classify_cellphone_event(EV_TYPE_HOTKEY, EV_EXIT_CI, MANDY_RESP_INVITE_UID, true, true),
            (PhoneEventAction::ExitMandyChatPassThrough, Some(0))
        );
        // 10. When not exposed (e.g. Pipework not done or on mission): always pass through
        assert_eq!(
            classify_cellphone_event(EV_TYPE_ITEM_SELECTED, MANDY_OBJ_ID, MANDY_OBJ_ID, false, false),
            (PhoneEventAction::PassThrough, None)
        );
        // 11. Lucia story male contacts route cleanly by index (0..STORY_MALE_COUNT)
        for i in 0..STORY_MALE_COUNT {
            let oid = STORY_MALE_OBJ_ID_BASE + i as u32;
            assert_eq!(
                classify_cellphone_event(EV_TYPE_ITEM_FOCUSED, oid, 0, false, true),
                (PhoneEventAction::PassThrough, Some(oid))
            );
            assert_eq!(
                classify_cellphone_event(EV_TYPE_ITEM_SELECTED, oid, oid, false, true),
                (PhoneEventAction::OpenStoryMaleChat(i), None)
            );
            assert_eq!(
                classify_cellphone_event(EV_TYPE_HOTKEY, EV_ACCEPT_CI, oid, false, true),
                (PhoneEventAction::OpenStoryMaleChat(i), None)
            );
        }
    }
}
