use crate::app::{LibraryView, SortMode};
use crate::backend::Backend;
use crate::characters::{CharacterLabel, WikiCharacter};
use gpui_kit::component::input::InputState;
use gpui_kit::prelude::*;
use gpui_kit::{Context, Entity, Image, Subscription, Window};
use mods_core::{CharacterInfo, ModInfo, Profile};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

mod actions;
mod view;

const BG: u32 = 0xf7f8f8;
const SURFACE: u32 = 0xffffff;
const TEXT: u32 = 0x1d1d1f;
const MUTED: u32 = 0x6b7280;
const BORDER: u32 = 0xe5e7eb;
const DARK_BG: u32 = 0x111214;
const DARK_SURFACE: u32 = 0x1b1c20;
const DARK_TEXT: u32 = 0xf5f5f7;
const DARK_MUTED: u32 = 0xa4a7b4;
const DARK_BORDER: u32 = 0x31333b;

#[derive(Clone)]
enum ConfirmAction {
    DeleteMod(ModInfo),
    DeleteCharacter(CharacterInfo),
}

pub struct AppView {
    backend: Arc<Backend>,
    profile: Option<Profile>,
    games: Vec<crate::xxmi::GameImporter>,
    labels: Vec<CharacterLabel>,
    characters: Vec<CharacterInfo>,
    mods: Vec<ModInfo>,
    pending: Vec<WikiCharacter>,
    new_mod_ids: HashSet<String>,
    known_mod_ids: Option<HashSet<String>>,
    selected_category: Option<String>,
    file_drag: bool,
    drag_character: Option<(String, gpui_kit::Task<()>)>,
    selected_mod_id: Option<String>,
    view: LibraryView,
    sort: SortMode,
    search: String,
    search_input: Entity<InputState>,
    character_name_input: Entity<InputState>,
    config_fields: Option<[Entity<InputState>; 5]>,
    modal_config: bool,
    modal_pending: bool,
    confirm: Option<ConfirmAction>,
    status: Option<(String, bool)>,
    status_id: u64,
    profile_epoch: u64,
    failed_covers: HashSet<String>,
    busy: HashSet<String>,
    toggle_feedback: HashMap<String, (bool, std::time::Instant)>,
    loading_covers: HashSet<String>,
    covers: HashMap<String, Arc<Image>>,
    brand_icon: Arc<Image>,
    game_icons: HashMap<String, Arc<Image>>,
    theme_dark: bool,
    sidebar_collapsed: bool,
    details_open: bool,
    inspected_id: Option<String>,
    character_page: bool,
    list_mode: bool,
    detail_focus: gpui_kit::FocusHandle,
    app_started: bool,
    _subscriptions: Vec<Subscription>,
}

impl AppView {
    pub fn new(backend: Arc<Backend>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("搜索模组、角色或编号"));
        let character_name_input = cx.new(|cx| InputState::new(window, cx).placeholder("角色名"));
        let subscriptions = vec![cx.observe(&search_input, |view, input, cx| {
            view.search = input.read(cx).value().to_string();
            cx.notify();
        })];
        let icon = |name: &str, bytes: &'static [u8]| {
            (
                name.to_string(),
                Arc::new(Image::from_bytes(
                    gpui_kit::ImageFormat::Png,
                    bytes.to_vec(),
                )),
            )
        };
        let game_icons = HashMap::from([
            icon(
                "zzmi",
                include_bytes!("../../resources/game-icons/zzmi.png"),
            ),
            icon(
                "gimi",
                include_bytes!("../../resources/game-icons/gimi.png"),
            ),
            icon(
                "srmi",
                include_bytes!("../../resources/game-icons/srmi.png"),
            ),
            icon(
                "wwmi",
                include_bytes!("../../resources/game-icons/wwmi.png"),
            ),
            icon(
                "efmi",
                include_bytes!("../../resources/game-icons/efmi.png"),
            ),
            icon(
                "himi",
                include_bytes!("../../resources/game-icons/himi.png"),
            ),
        ]);
        Self {
            backend,
            profile: None,
            games: Vec::new(),
            labels: Vec::new(),
            characters: Vec::new(),
            mods: Vec::new(),
            pending: Vec::new(),
            new_mod_ids: HashSet::new(),
            known_mod_ids: None,
            selected_category: None,
            file_drag: false,
            drag_character: None,
            selected_mod_id: None,
            view: LibraryView::All,
            sort: SortMode::Character,
            search: String::new(),
            search_input,
            character_name_input,
            config_fields: None,
            modal_config: false,
            modal_pending: false,
            confirm: None,
            status: None,
            status_id: 0,
            profile_epoch: 0,
            failed_covers: HashSet::new(),
            busy: HashSet::new(),
            toggle_feedback: HashMap::new(),
            loading_covers: HashSet::new(),
            covers: HashMap::new(),
            brand_icon: Arc::new(Image::from_bytes(
                gpui_kit::ImageFormat::Png,
                include_bytes!("../../resources/lia.png").to_vec(),
            )),
            game_icons,
            theme_dark: false,
            sidebar_collapsed: false,
            details_open: true,
            inspected_id: None,
            character_page: false,
            list_mode: false,
            detail_focus: cx.focus_handle(),
            app_started: false,
            _subscriptions: subscriptions,
        }
    }
}
