use super::{AppView, ConfirmAction};
use crate::StartupLaunch;
use crate::app::label_for;
use crate::xxmi::GameImporter;
use gpui_kit::component::input::InputState;
use gpui_kit::prelude::*;
use gpui_kit::{Context, Image, ImageFormat, Window};
use mods_core::{CharacterInfo, ModInfo, Profile};
use std::sync::Arc;

impl AppView {
    pub(crate) fn start(
        &mut self,
        startup_launch: Result<Option<StartupLaunch>, String>,
        cx: &mut Context<Self>,
    ) {
        if self.app_started {
            return;
        }
        self.app_started = true;
        cx.spawn(async move |this, cx| {
            let (backend, games, profile) = this
                .update(cx, |view, _| {
                    (
                        view.backend.clone(),
                        view.backend.list_games().ok(),
                        view.backend.get_profile(),
                    )
                })
                .ok()?;

            let backend_bg = backend.clone();
            let (labels, characters, mods, pending) = cx
                .background_spawn(async move {
                    (
                        backend_bg.list_character_labels().ok(),
                        backend_bg.list_characters().ok(),
                        backend_bg.list_mods().ok(),
                        backend_bg.list_pending_characters(false).await.ok(),
                    )
                })
                .await;

            let profile_error = match &profile {
                Ok(Some(_)) => None,
                Ok(None) => Some("请先填写并保存配置".to_string()),
                Err(error) => Some(error.clone()),
            };
            let profile = profile.ok().flatten();

            let launch_result = match startup_launch {
                Ok(Some(launch)) => Some(
                    cx.background_spawn(async move {
                        match launch {
                            StartupLaunch::Current => backend.launch_game(),
                            StartupLaunch::Game(id) => backend.launch_game_by_id(id),
                        }
                    })
                    .await,
                ),
                Ok(None) => None,
                Err(error) => Some(Err(error)),
            };

            this.update(cx, |view, cx| {
                view.games = games.unwrap_or_default();
                view.profile = profile.clone();
                if let Some(labels) = labels {
                    view.labels = labels;
                }
                view.characters = characters.unwrap_or_default();
                view.mods = mods.unwrap_or_default();
                if let Some(pending) = pending {
                    view.pending = pending;
                }
                if profile.is_none() {
                    view.modal_config = true;
                } else {
                    view.remember_mods(true);
                }
                match launch_result {
                    Some(Ok(())) => view.set_status("已启动游戏", true, cx),
                    Some(Err(error)) => view.set_status(error, false, cx),
                    None => {
                        if let Some(error) = profile_error {
                            view.set_status(error, false, cx);
                        }
                    }
                }
                cx.notify();
            })
            .ok();
            Some(())
        })
        .detach();
    }

    fn reset_library(&mut self) {
        self.profile_epoch += 1;
        self.covers.clear();
        self.failed_covers.clear();
        self.loading_covers.clear();
        self.toggle_feedback.clear();
        self.mods.clear();
        self.characters.clear();
        self.pending.clear();
        self.labels.clear();
        self.selected_category = None;
        self.selected_mod_id = None;
        self.inspected_id = None;
        self.view = super::LibraryView::All;
        self.known_mod_ids = None;
        self.new_mod_ids.clear();
        self.character_page = false;
    }

    pub fn remember_mods(&mut self, mark_new: bool) {
        // Keep the same release order in the gallery, the character index and preview navigation.
        let order: std::collections::HashMap<_, _> = self
            .entries()
            .into_iter()
            .enumerate()
            .map(|(index, entry)| (entry.name.to_ascii_lowercase(), index))
            .collect();
        self.mods.sort_by_cached_key(|item| {
            order
                .get(&item.character.to_ascii_lowercase())
                .copied()
                .unwrap_or(usize::MAX)
        });
        let ids: std::collections::HashSet<String> =
            self.mods.iter().map(|item| item.id.clone()).collect();
        if let Some(known) = &self.known_mod_ids
            && mark_new
        {
            for item in &self.mods {
                if !known.contains(&item.id) {
                    self.new_mod_ids.insert(item.id.clone());
                }
            }
        }
        self.new_mod_ids.retain(|id| ids.contains(id));
        self.covers.retain(|id, _| ids.contains(id));
        self.failed_covers.retain(|id| ids.contains(id));
        self.known_mod_ids = Some(ids);
    }

    pub fn set_status(&mut self, text: impl Into<String>, ok: bool, cx: &mut Context<Self>) {
        self.status_id += 1;
        let id = self.status_id;
        self.status = Some((text.into(), ok));
        cx.notify();
        if ok {
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(2800))
                    .await;
                this.update(cx, |view, cx| {
                    if view.status_id == id {
                        view.status = None;
                        cx.notify();
                    }
                })
                .ok();
            })
            .detach();
        }
    }

    fn reload_all(&mut self, mark_new: bool, cx: &mut Context<Self>) {
        self.busy.insert("refresh".into());
        let epoch = self.profile_epoch;
        let backend = self.backend.clone();
        cx.spawn(async move |this, cx| {
            let backend_bg = backend.clone();
            let (labels, characters, mods, pending) = cx
                .background_spawn(async move {
                    (
                        backend_bg.list_character_labels().ok(),
                        backend_bg.list_characters().ok(),
                        backend_bg.list_mods(),
                        backend_bg.list_pending_characters(false).await.ok(),
                    )
                })
                .await;
            this.update(cx, |view, cx| {
                if view.profile_epoch != epoch {
                    return;
                }
                view.busy.remove("refresh");
                if let Some(labels) = labels {
                    view.labels = labels;
                }
                if let Some(list) = characters {
                    view.characters = list;
                }
                match mods {
                    Ok(list) => {
                        view.mods = list;
                        view.remember_mods(mark_new);
                        view.failed_covers.clear();

                        if mark_new {
                            view.set_status(
                                format!("已刷新 · 共 {} 个模组", view.mods.len()),
                                true,
                                cx,
                            );
                        }
                    }
                    Err(error) => view.set_status(error, false, cx),
                }
                if let Some(pending) = pending {
                    view.pending = pending;
                }
                cx.notify();
            })
            .ok();
            Some(())
        })
        .detach();
    }

    pub fn refresh_characters_and_pending(&mut self, cx: &mut Context<Self>) {
        let backend = self.backend.clone();
        cx.spawn(async move |this, cx| {
            let backend_bg = backend.clone();
            let (characters, pending) = cx
                .background_spawn(async move {
                    (
                        backend_bg.list_characters().ok(),
                        backend_bg.list_pending_characters(false).await.ok(),
                    )
                })
                .await;
            this.update(cx, |view, cx| {
                if let Some(characters) = characters {
                    view.characters = characters;
                }
                if let Some(pending) = pending {
                    view.pending = pending;
                }
                cx.notify();
            })
            .ok();
            Some(())
        })
        .detach();
    }

    pub fn refresh_library(&mut self, cx: &mut Context<Self>) {
        if !self.busy.contains("refresh") {
            self.reload_all(true, cx);
            cx.notify();
        }
    }

    pub fn refresh_wiki(&mut self, cx: &mut Context<Self>) {
        if self.busy.contains("wiki") {
            return;
        }
        self.busy.insert("wiki".to_string());
        cx.notify();
        let backend = self.backend.clone();
        cx.spawn(async move |this, cx| {
            let backend_bg = backend.clone();
            let result = cx
                .background_spawn(async move {
                    let pending = backend_bg.list_pending_characters(true).await;
                    let labels = backend_bg.list_character_labels().ok();
                    let mods = backend_bg.list_mods().ok();
                    let characters = backend_bg.list_characters().ok();
                    (pending, labels, mods, characters)
                })
                .await;
            this.update(cx, |view, cx| {
                view.busy.remove("wiki");
                match result.0 {
                    Ok(pending) => view.pending = pending,
                    Err(error) => view.set_status(error, false, cx),
                }
                if let Some(labels) = result.1 {
                    view.labels = labels;
                }
                if let Some(mods) = result.2 {
                    view.mods = mods;
                    view.remember_mods(false);
                }
                if let Some(characters) = result.3 {
                    view.characters = characters;
                }
                cx.notify();
            })
            .ok();
            Some(())
        })
        .detach();
    }

    pub fn set_mod_exclusivity(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if !self.busy.is_empty() {
            return;
        }
        self.busy.insert("mod-exclusivity".into());
        cx.notify();
        let backend = self.backend.clone();
        cx.spawn(async move |this, cx| {
            let (result, mods) = cx
                .background_spawn(async move {
                    let result = backend.set_mod_exclusivity(enabled);
                    (result, backend.list_mods().ok())
                })
                .await;
            this.update(cx, |view, cx| {
                view.busy.remove("mod-exclusivity");
                if let Some(mods) = mods {
                    view.mods = mods;
                    view.toggle_feedback.clear();
                }
                match result {
                    Ok(profile) => {
                        view.profile = Some(profile);
                        let message = if enabled {
                            "已开启同角色互斥"
                        } else {
                            "已关闭同角色互斥"
                        };
                        view.set_status(message, true, cx);
                    }
                    Err(error) => view.set_status(error, false, cx),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub fn toggle_mod(&mut self, item: ModInfo, cx: &mut Context<Self>) {
        let exclusive = self
            .profile
            .as_ref()
            .is_some_and(|profile| profile.exclusive_character_mods)
            && !item.character.is_empty()
            && !item.character.eq_ignore_ascii_case(mods_core::OTHER_CHARACTER);
        if self.busy.contains("mod-exclusivity")
            || self.busy.contains(&item.id)
            || (exclusive
                && self.mods.iter().any(|existing| {
                    existing.character.eq_ignore_ascii_case(&item.character)
                        && self.busy.contains(&existing.id)
                }))
        {
            return;
        }
        self.inspected_id = Some(item.id.clone());
        let target = !item.enabled;
        self.toggle_feedback.remove(&item.id);
        let had_character = item.character.is_empty()
            || self
                .characters
                .iter()
                .any(|character| character.name.eq_ignore_ascii_case(&item.character));
        let label = label_for(&item.character, &self.labels);
        self.busy.insert(item.id.clone());
        cx.notify();
        let backend = self.backend.clone();
        cx.spawn(async move |this, cx| {
            let backend_bg = backend.clone();
            let id = item.id.clone();
            let result = cx
                .background_spawn(async move {
                    if target {
                        backend_bg.enable_mod(&id)
                    } else {
                        backend_bg.disable_mod(&id)
                    }
                })
                .await;
            let ok = result.is_ok();
            let message = match result {
                Ok(()) => {
                    if target && !had_character {
                        format!("已开启 {}（已自动创建角色 {label}）", item.name)
                    } else if target {
                        format!("已开启 {}", item.name)
                    } else {
                        format!("已关闭 {}", item.name)
                    }
                }
                Err(error) => error,
            };
            let refresh = ok && target;
            this.update(cx, |view, cx| {
                view.busy.remove(&item.id);
                if ok {
                    for existing in &mut view.mods {
                        if existing.id == item.id {
                            existing.enabled = target;
                            view.toggle_feedback
                                .insert(item.id.clone(), (target, std::time::Instant::now()));
                        } else if target
                            && exclusive
                            && existing.character.eq_ignore_ascii_case(&item.character)
                        {
                            existing.enabled = false;
                            view.toggle_feedback.remove(&existing.id);
                        }
                    }
                }
                view.set_status(message, ok, cx);
                cx.notify();
            })
            .ok();
            if refresh {
                this.update(cx, |view, cx| view.refresh_characters_and_pending(cx))
                    .ok();
            }
            Some(())
        })
        .detach();
    }

    pub fn load_cover(&mut self, id: String, cx: &mut Context<Self>) {
        if self.covers.contains_key(&id)
            || self.loading_covers.contains(&id)
            || self.failed_covers.contains(&id)
        {
            return;
        }
        let epoch = self.profile_epoch;
        self.loading_covers.insert(id.clone());
        let backend = self.backend.clone();
        cx.spawn(async move |this, cx| {
            let backend_bg = backend.clone();
            let id_bg = id.clone();
            let image = cx
                .background_spawn(async move {
                    backend_bg
                        .get_mod_cover(&id_bg)
                        .ok()
                        .flatten()
                        .map(|cover| {
                            let format = match cover.mime.as_str() {
                                "image/jpeg" => ImageFormat::Jpeg,
                                "image/webp" => ImageFormat::Webp,
                                "image/gif" => ImageFormat::Gif,
                                "image/bmp" => ImageFormat::Bmp,
                                _ => ImageFormat::Png,
                            };
                            Arc::new(Image::from_bytes(format, cover.bytes))
                        })
                })
                .await;
            this.update(cx, |view, cx| {
                if view.profile_epoch != epoch {
                    return;
                }
                view.loading_covers.remove(&id);
                if let Some(image) = image {
                    view.covers.entry(id.clone()).or_insert(image);
                } else {
                    view.failed_covers.insert(id.clone());
                }
                cx.notify();
            })
            .ok();
            Some(())
        })
        .detach();
    }

    pub fn import_cover(&mut self, item: ModInfo, cx: &mut Context<Self>) {
        if self.busy.contains(&item.id) {
            return;
        }
        self.busy.insert(item.id.clone());
        cx.notify();
        let backend = self.backend.clone();
        cx.spawn(async move |this, cx| {
            let backend_bg = backend.clone();
            let id = item.id.clone();
            let result = cx
                .background_spawn(async move {
                    backend_bg
                        .import_mod_cover_from_clipboard(&id)
                        .map(|cover| {
                            let format = match cover.mime.as_str() {
                                "image/jpeg" => ImageFormat::Jpeg,
                                "image/webp" => ImageFormat::Webp,
                                "image/gif" => ImageFormat::Gif,
                                "image/bmp" => ImageFormat::Bmp,
                                _ => ImageFormat::Png,
                            };
                            Arc::new(Image::from_bytes(format, cover.bytes))
                        })
                })
                .await;
            this.update(cx, |view, cx| {
                view.busy.remove(&item.id);
                match result {
                    Ok(image) => {
                        view.covers.insert(item.id.clone(), image);
                        for existing in &mut view.mods {
                            if existing.id == item.id {
                                existing.has_cover = true;
                            }
                        }
                        view.set_status(format!("已为 {} 更新封面", item.name), true, cx);
                    }
                    Err(error) => view.set_status(error, false, cx),
                }
                cx.notify();
            })
            .ok();
            Some(())
        })
        .detach();
    }

    pub fn open_folder(&mut self, item: ModInfo, cx: &mut Context<Self>) {
        if self.busy.contains("open-folder") {
            return;
        }
        self.busy.insert("open-folder".to_string());
        cx.notify();
        let backend = self.backend.clone();
        cx.spawn(async move |this, cx| {
            let backend_bg = backend.clone();
            let id = item.id.clone();
            let result = cx
                .background_spawn(async move { backend_bg.open_mod_folder(&id) })
                .await;
            this.update(cx, |view, cx| {
                view.busy.remove("open-folder");
                if let Err(error) = result {
                    view.set_status(error, false, cx);
                }
                cx.notify();
            })
            .ok();
            Some(())
        })
        .detach();
    }

    pub fn request_delete_mod(&mut self, item: ModInfo, cx: &mut Context<Self>) {
        self.confirm = Some(ConfirmAction::DeleteMod(item));
        cx.notify();
    }

    pub fn request_delete_character(&mut self, character: CharacterInfo, cx: &mut Context<Self>) {
        self.confirm = Some(ConfirmAction::DeleteCharacter(character));
        cx.notify();
    }

    pub fn confirm_action(&mut self, cx: &mut Context<Self>) {
        let Some(action) = self.confirm.take() else {
            return;
        };
        cx.notify();
        let backend = self.backend.clone();
        cx.spawn(async move |this, cx| {
            let backend_bg = backend.clone();
            match action {
                ConfirmAction::DeleteMod(item) => {
                    let id = item.id.clone();
                    let backend_delete = backend_bg.clone();
                    let result = cx
                        .background_spawn(async move { backend_delete.delete_mod(&id) })
                        .await;
                    let backend_list = backend_bg.clone();
                    let (characters, mods) = cx
                        .background_spawn(async move {
                            (
                                backend_list.list_characters().ok(),
                                backend_list.list_mods().ok(),
                            )
                        })
                        .await;
                    this.update(cx, |view, cx| {
                        match result {
                            Ok(backup) => view.set_status(
                                format!("已删除 {}（已移至 {backup}）", item.name),
                                true,
                                cx,
                            ),
                            Err(error) => view.set_status(error, false, cx),
                        }
                        if let Some(characters) = characters {
                            view.characters = characters;
                        }
                        if let Some(mods) = mods {
                            view.mods = mods;
                            view.remember_mods(false);
                            if view.selected_mod_id.as_ref().is_some_and(|selected| {
                                !view.mods.iter().any(|item| &item.id == selected)
                            }) {
                                view.selected_mod_id = None;
                            }
                        }
                        cx.notify();
                    })
                    .ok();
                }
                ConfirmAction::DeleteCharacter(character) => {
                    let name = character.name.clone();
                    let backend_delete = backend_bg.clone();
                    let result = cx
                        .background_spawn(async move { backend_delete.delete_character(&name) })
                        .await;
                    let backend_list = backend_bg.clone();
                    let (characters, pending) = cx
                        .background_spawn(async move {
                            (
                                backend_list.list_characters().ok(),
                                backend_list.list_pending_characters(false).await.ok(),
                            )
                        })
                        .await;
                    this.update(cx, |view, cx| {
                        match result {
                            Ok(()) => view.set_status(
                                format!("已删除角色 {}", label_for(&character.name, &view.labels)),
                                true,
                                cx,
                            ),
                            Err(error) => view.set_status(error, false, cx),
                        }
                        if let Some(characters) = characters {
                            view.characters = characters;
                        }
                        if let Some(pending) = pending {
                            view.pending = pending;
                        }
                        cx.notify();
                    })
                    .ok();
                }
            }
            Some(())
        })
        .detach();
    }

    pub fn cancel_confirm(&mut self, cx: &mut Context<Self>) {
        self.confirm = None;
        cx.notify();
    }

    pub fn create_character(&mut self, name: String, cx: &mut Context<Self>) {
        let name = name.trim().to_string();
        if name.is_empty() || self.busy.contains("create-character") {
            return;
        }
        self.busy.insert("create-character".to_string());
        cx.notify();
        let backend = self.backend.clone();
        cx.spawn(async move |this, cx| {
            let backend_bg = backend.clone();
            let name_bg = name.clone();
            let result = cx
                .background_spawn(async move {
                    let created = backend_bg.create_character(&name_bg);
                    let characters = backend_bg.list_characters().ok();
                    let pending = backend_bg.list_pending_characters(false).await.ok();
                    (created, characters, pending)
                })
                .await;
            this.update(cx, |view, cx| {
                view.busy.remove("create-character");
                match result.0 {
                    Ok(character) => {
                        view.set_status(
                            format!(
                                "已创建角色 {}（{}）",
                                label_for(&character.name, &view.labels),
                                character.file_name
                            ),
                            true,
                            cx,
                        );
                        view.modal_pending = false;
                    }
                    Err(error) => view.set_status(error, false, cx),
                }
                if let Some(characters) = result.1 {
                    view.characters = characters;
                }
                if let Some(pending) = result.2 {
                    view.pending = pending;
                }
                cx.notify();
            })
            .ok();
            Some(())
        })
        .detach();
    }

    pub fn create_named_character(&mut self, cx: &mut Context<Self>) {
        let name = self.character_name_input.read(cx).value().to_string();
        let name = name.trim().to_string();
        if !name.is_empty() {
            self.create_character(name, cx);
        }
    }

    pub fn toggle_theme(&mut self, cx: &mut Context<Self>) {
        self.theme_dark = !self.theme_dark;
        cx.notify();
    }

    pub fn open_config(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.modal_config = true;
        self.prepare_config_fields(self.profile.clone(), window, cx);
        cx.notify();
    }

    pub fn open_config_for_game(
        &mut self,
        game: &GameImporter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let draft = Profile {
            game: game.name.clone(),
            migoto_root: game.root.clone().into(),
            mods_dir: game.mods_dir.clone().into(),
            library_dir: game.library_dir.clone().into(),
            forward_key: self
                .profile
                .as_ref()
                .map(|profile| profile.forward_key.clone())
                .unwrap_or_else(|| "k".to_string()),
            exclusive_character_mods: false,
        };
        self.modal_config = true;
        self.prepare_config_fields(Some(draft), window, cx);
        cx.notify();
    }

    pub fn prepare_config_fields(
        &mut self,
        profile: Option<Profile>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let draft = profile.unwrap_or_else(|| Profile {
            game: String::new(),
            migoto_root: Default::default(),
            mods_dir: Default::default(),
            library_dir: Default::default(),
            forward_key: "k".to_string(),
            exclusive_character_mods: false,
        });
        let fields = [
            draft.game,
            draft.migoto_root.to_string_lossy().into_owned(),
            draft.mods_dir.to_string_lossy().into_owned(),
            draft.library_dir.to_string_lossy().into_owned(),
            draft.forward_key,
        ];
        self.config_fields = Some(std::array::from_fn(|index| {
            let value = fields[index].clone();
            cx.new(|cx| InputState::new(window, cx).default_value(value))
        }));
    }

    pub fn save_config(&mut self, cx: &mut Context<Self>) {
        let Some(fields) = &self.config_fields else {
            return;
        };
        let values: Vec<String> = fields
            .iter()
            .map(|field| field.read(cx).value().to_string())
            .collect();
        let game = values[0].trim().to_string();
        let migoto_root = values[1].trim().to_string();
        let mods_dir = values[2].trim().to_string();
        let library_dir = values[3].trim().to_string();
        let forward_key = values[4].trim().to_string();
        if game.is_empty() || migoto_root.is_empty() || mods_dir.is_empty() {
            self.set_status("请填写游戏名、3DMigoto 根目录与 Mods 目录", false, cx);
            return;
        }
        let profile = Profile {
            game,
            migoto_root: migoto_root.into(),
            mods_dir: mods_dir.into(),
            library_dir: library_dir.into(),
            forward_key,
            exclusive_character_mods: false,
        };
        self.busy.insert("save-config".to_string());
        cx.notify();
        let backend = self.backend.clone();
        cx.spawn(async move |this, cx| {
            let backend_bg = backend.clone();
            let result = cx
                .background_spawn(async move {
                    let saved = backend_bg.save_profile(profile);
                    let games = backend_bg.list_games().ok();
                    (saved, games)
                })
                .await;
            this.update(cx, |view, cx| {
                view.busy.remove("save-config");
                match result.0 {
                    Ok(saved) => {
                        view.profile = Some(saved);
                        view.modal_config = false;
                        view.config_fields = None;
                        view.reset_library();
                        view.set_status("游戏配置已保存", true, cx);
                        view.reload_all(false, cx);
                    }
                    Err(error) => view.set_status(error, false, cx),
                }
                if let Some(games) = result.1 {
                    view.games = games;
                }
                cx.notify();
            })
            .ok();
            Some(())
        })
        .detach();
    }

    pub fn select_game(&mut self, game: GameImporter, window: &mut Window, cx: &mut Context<Self>) {
        if game.active || !self.busy.is_empty() {
            return;
        }
        if !game.configured {
            self.open_config_for_game(&game, window, cx);
            return;
        }
        self.search_input
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.busy.insert("switch-game".to_string());
        cx.notify();
        let backend = self.backend.clone();
        cx.spawn(async move |this, cx| {
            let backend_bg = backend.clone();
            let importer = game.id.clone();
            let result = cx
                .background_spawn(async move {
                    let switched = backend_bg.switch_game(&importer);
                    let games = backend_bg.list_games().ok();
                    (switched, games)
                })
                .await;
            this.update(cx, |view, cx| {
                view.busy.remove("switch-game");
                if let Some(games) = result.1 {
                    view.games = games;
                }
                match result.0 {
                    Ok(Some(profile)) => {
                        view.profile = Some(profile);
                        view.reset_library();
                        view.reload_all(false, cx);
                        view.set_status(format!("已切换到{}", game.name), true, cx);
                    }
                    Ok(None) => view.set_status("该游戏尚未配置 Profile", false, cx),
                    Err(error) => view.set_status(error, false, cx),
                }
                cx.notify();
            })
            .ok();
            Some(())
        })
        .detach();
    }

    pub fn launch_game(&mut self, cx: &mut Context<Self>) {
        if self.busy.contains("launch") {
            return;
        }
        self.busy.insert("launch".to_string());
        cx.notify();
        let backend = self.backend.clone();
        cx.spawn(async move |this, cx| {
            let backend_bg = backend.clone();
            let result = cx
                .background_spawn(async move { backend_bg.launch_game() })
                .await;
            this.update(cx, |view, cx| {
                view.busy.remove("launch");
                match result {
                    Ok(()) => view.set_status("已启动游戏", true, cx),
                    Err(error) => view.set_status(error, false, cx),
                }
                cx.notify();
            })
            .ok();
            Some(())
        })
        .detach();
    }

    pub fn open_pending(&mut self, cx: &mut Context<Self>) {
        self.modal_pending = true;
        cx.notify();
    }

    pub fn close_pending(&mut self, cx: &mut Context<Self>) {
        self.modal_pending = false;
        cx.notify();
    }

    pub fn close_config(&mut self, cx: &mut Context<Self>) {
        self.modal_config = false;
        cx.notify();
    }

    pub fn select_mod(&mut self, id: String, cx: &mut Context<Self>) {
        let has_cover = self
            .mods
            .iter()
            .find(|item| item.id == id)
            .is_some_and(|item| item.has_cover);
        self.new_mod_ids.remove(&id);
        self.inspected_id = Some(id.clone());
        self.selected_mod_id = Some(id.clone());
        if has_cover {
            self.load_cover(id, cx);
        }
        cx.notify();
    }

    pub fn select_view(&mut self, view: super::LibraryView, cx: &mut Context<Self>) {
        if view == super::LibraryView::Other {
            self.selected_category = None;
        }
        self.view = view;
        cx.notify();
    }

    pub fn select_category(&mut self, name: String, cx: &mut Context<Self>) {
        self.character_page = false;
        self.view = super::LibraryView::All;
        self.selected_category = Some(name);
        cx.notify();
    }

    pub fn import_dropped_mods(&mut self, paths: Vec<std::path::PathBuf>, cx: &mut Context<Self>) {
        if self.busy.contains("import-mods") || self.busy.contains("switch-game") {
            self.set_status("请等待当前操作完成后再导入", false, cx);
            return;
        }
        let Some(profile) = self.profile.clone() else {
            self.set_status("请先保存游戏配置", false, cx);
            return;
        };
        let character = self
            .selected_category
            .clone()
            .unwrap_or_else(|| mods_core::OTHER_CHARACTER.to_string());
        let backend = self.backend.clone();
        let epoch = self.profile_epoch;
        self.busy.insert("import-mods".into());
        self.set_status(format!("正在导入 {} 项…", paths.len()), true, cx);
        cx.spawn(async move |this, cx| {
            let (count, mut errors, mods) = cx
                .background_spawn(async move {
                    backend.import_dropped_mods(&profile, paths, &character)
                })
                .await;
            let _ = this.update(cx, |view, cx| {
                view.busy.remove("import-mods");
                if view.profile_epoch != epoch {
                    return;
                }
                match mods {
                    Ok(mods) => {
                        view.mods = mods;
                        view.remember_mods(true);
                        view.failed_covers.clear();
                    }
                    Err(error) => errors.push(format!("刷新模组库失败：{error}")),
                }
                let mut message = format!("已导入 {count} 个模组");
                if let Some(error) = errors.first() {
                    message.push_str(&format!(" · {} 项失败 · {error}", errors.len()));
                }
                view.set_status(message, errors.is_empty(), cx);
            });
        })
        .detach();
    }
}
