use super::*;
use gpui_kit::base::animation::EffectTransition;
use gpui_kit::component::{Disableable, switch::Switch};
impl AppView {
    pub(super) fn render_titlebar(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Div {
        let text = self.text();
        let muted = self.muted();
        let border = self.border();
        let surface = self.surface();
        let hover = self.hover_bg();
        let compact = window.viewport_size().width < px(1460.0);

        let mut bar = div()
            .flex()
            .flex_row()
            .items_center()
            .gap_2()
            .h(px(52.0))
            .flex_shrink_0()
            .px_3()
            .bg(rgb(surface))
            .border_b_1()
            .border_color(rgb(border));

        let mut window_controls = div().flex().flex_row().items_center().flex_shrink_0();
        for (id, color, area, action) in [
            ("window-minimize", 0xfebc2e, WindowControlArea::Min, 1_u8),
            ("window-maximize", 0x28c840, WindowControlArea::Max, 2_u8),
            ("window-close", 0xff5f57, WindowControlArea::Close, 0_u8),
        ] {
            let _ = action;
            let button = div()
                .id(id)
                .flex()
                .items_center()
                .justify_center()
                .w(px(20.0))
                .h(px(20.0))
                .rounded_full()
                .cursor_pointer()
                .child(div().w(px(12.0)).h(px(12.0)).rounded_full().bg(rgb(color)));
            #[cfg(target_os = "windows")]
            let button = button.window_control_area(area);
            #[cfg(not(target_os = "windows"))]
            let button = button.on_click(cx.listener(move |_view, _, window, _cx| match action {
                0 => window.remove_window(),
                1 => window.minimize_window(),
                _ => window.zoom_window(),
            }));
            window_controls = window_controls.child(button);
        }
        bar = bar
            .child(
                div()
                    .id("titlebar-brand")
                    .flex()
                    .items_center()
                    .gap_2()
                    .h_full()
                    .window_control_area(WindowControlArea::Drag)
                    .child(img(self.brand_icon.clone()).w(px(20.0)).h(px(20.0)))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                            .text_color(rgb(text))
                            .child("LiAmods"),
                    ),
            )
            .child(
                div()
                    .id("toggle-sidebar")
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(px(26.0))
                    .h(px(26.0))
                    .rounded_md()
                    .text_color(rgb(muted))
                    .cursor_pointer()
                    .hover(move |style| style.bg(rgb(hover)))
                    .on_click(cx.listener(|view, _, _window, cx| {
                        view.sidebar_collapsed = !view.sidebar_collapsed;
                        cx.notify();
                    }))
                    .child(if self.sidebar_collapsed { "☰" } else { "☷" }),
            )
            .child(div().w(px(1.0)).h(px(16.0)).bg(rgb(border)).mx_1());

        let mut games = div().flex().flex_row().items_center().gap_1();
        for game in &self.games {
            let game = game.clone();
            let active = game.active;
            let configured = game.configured;
            let name = game.name.clone();
            let icon = self.game_icons.get(&game.id.to_ascii_lowercase()).cloned();
            let show_name = active || !compact;
            games = games.child(
                div()
                    .id(SharedString::from(format!("game-{}", game.id)))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_1()
                    .when_some(icon, |this, image| {
                        this.child(
                            img(image)
                                .size(px(26.0))
                                .rounded_md()
                                .object_fit(gpui_kit::ObjectFit::Cover),
                        )
                    })
                    .when(show_name, |this| {
                        this.child(SharedString::from(format!(
                            "{}{}",
                            name,
                            if configured { "" } else { " ·" }
                        )))
                    })
                    .px(px(6.0))
                    .py(px(2.0))
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(if active { app::ACCENT_COLOR } else { surface }))
                    .when(active, |this| this.bg(rgb(self.active_bg())))
                    .text_xs()
                    .text_color(rgb(if active { text } else { muted }))
                    .cursor_pointer()
                    .hover(move |style| style.bg(rgb(hover)))
                    .on_click(cx.listener(move |view, _, window, cx| {
                        view.select_game(game.clone(), window, cx);
                    })),
            );
        }
        if self.games.is_empty() {
            let name = self
                .profile
                .as_ref()
                .map(|profile| profile.game.trim())
                .filter(|name| !name.is_empty())
                .unwrap_or("未发现游戏");
            games = games.child(
                div()
                    .max_w(px(180.0))
                    .truncate()
                    .text_xs()
                    .text_color(rgb(muted))
                    .child(name.to_owned()),
            );
        }
        bar = bar
            .child(games)
            .child(
                self.top_button("配置".into(), "config".into(), cx, |view, window, cx| {
                    view.open_config(window, cx);
                })
                .flex_shrink_0()
                .ml_1(),
            )
            .child(
                div()
                    .id("theme")
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(28.0))
                    .flex_shrink_0()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(move |style| style.bg(rgb(hover)))
                    .on_click(cx.listener(|view, _, _, cx| view.toggle_theme(cx)))
                    .child(icon(
                        if self.theme_dark { "sun" } else { "moon" },
                        15.0,
                        muted,
                    )),
            );
        bar = bar.child(
            div()
                .id("titlebar-drag")
                .flex_1()
                .h_full()
                .window_control_area(WindowControlArea::Drag),
        );

        bar.child(window_controls)
    }

    pub(super) fn render_launch_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let launching = self.busy.contains("launch");
        div()
            .id("launch-game")
            .absolute()
            .right_5()
            .bottom_5()
            .flex()
            .items_center()
            .justify_center()
            .gap_2()
            .w(px(168.0))
            .h(px(48.0))
            .rounded_lg()
            .shadow_lg()
            .bg(rgb(if launching { 0x4c628e } else { 0x2459d4 }))
            .text_color(rgb(0xffffff))
            .text_base()
            .font_weight(FontWeight::BOLD)
            .when(!launching, |button| {
                button
                    .cursor_pointer()
                    .hover(|style| style.bg(rgb(0x1949bc)))
                    .active(|style| style.bg(rgb(0x153d9f)))
                    .on_click(cx.listener(|view, _, window, cx| {
                        if view.profile.is_some() {
                            view.launch_game(cx);
                        } else {
                            view.open_config(window, cx);
                        }
                    }))
            })
            .child(icon("play", 18.0, 0xffffff))
            .child(if launching { "启动中…" } else { "启动游戏" })
    }

    pub(super) fn render_sidebar(&self, cx: &mut Context<Self>) -> gpui_kit::Div {
        let accent = self.accent();
        let text = self.text();
        let muted = self.muted();
        let border = self.border();
        let surface = self.surface();
        let active_bg = self.active_bg();
        let hover = self.hover_bg();
        let entries = self.entries();
        let new_counts = app::new_mod_counts(&self.mods, &self.new_mod_ids);

        let mut sidebar = div()
            .flex()
            .flex_col()
            .w(px(SIDEBAR_WIDTH))
            .flex_shrink_0()
            .h_full()
            .bg(rgb(surface))
            .border_r_1()
            .border_color(rgb(border));
        let enabled = self.mods.iter().filter(|item| item.enabled).count();
        let other = self
            .mods
            .iter()
            .filter(|item| item.character.eq_ignore_ascii_case("other"))
            .count();
        let mut library = div()
            .flex()
            .flex_col()
            .gap_1()
            .p_3()
            .border_b_1()
            .border_color(rgb(border))
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(muted))
                    .px_2()
                    .py_1()
                    .child("模组库"),
            );
        for (view, label, count) in [
            (LibraryView::All, "全部模组", self.mods.len()),
            (LibraryView::Enabled, "已开启", enabled),
            (LibraryView::Disabled, "已关闭", self.mods.len() - enabled),
            (LibraryView::Other, "未分类", other),
            (
                LibraryView::MissingCover,
                "缺封面",
                self.mods.iter().filter(|m| !m.has_cover).count(),
            ),
        ] {
            let active = !self.character_page && self.view == view;
            library = library.child(
                div()
                    .id(format!("library-{view:?}"))
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_3()
                    .h(px(34.0))
                    .rounded_md()
                    .text_sm()
                    .cursor_pointer()
                    .text_color(rgb(if active { accent } else { text }))
                    .when(active, |row| {
                        row.bg(rgb(active_bg))
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    })
                    .when(!active, |row| row.hover(move |style| style.bg(rgb(hover))))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        app.character_page = false;
                        app.selected_category = None;
                        app.select_view(view, cx)
                    }))
                    .child(label)
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(if active { accent } else { muted }))
                            .child(count.to_string()),
                    ),
            );
        }
        sidebar = sidebar.child(library);

        sidebar = sidebar.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .h(px(42.0))
                .px_3()
                .border_b_1()
                .border_color(rgb(border))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                .text_color(rgb(text))
                                .child("角色列表"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(muted))
                                .child(SharedString::from(entries.len().to_string())),
                        ),
                )
                .child(
                    div()
                        .id("collapse-sidebar")
                        .flex()
                        .items_center()
                        .justify_center()
                        .w(px(24.0))
                        .h(px(24.0))
                        .rounded_md()
                        .text_color(rgb(muted))
                        .cursor_pointer()
                        .hover(move |style| style.bg(rgb(hover)))
                        .on_click(cx.listener(|view, _, _window, cx| {
                            view.sidebar_collapsed = true;
                            cx.notify();
                        }))
                        .child("‹"),
                ),
        );

        let mut list = div()
            .id("sidebar-scroll")
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.0))
            .overflow_y_scroll()
            .gap(px(2.0))
            .px_2()
            .py_2();
        if entries.is_empty() {
            list = list.child(
                div()
                    .px_2()
                    .py_4()
                    .text_xs()
                    .text_color(rgb(muted))
                    .child("暂无角色分类"),
            );
        }
        for entry in &entries {
            let selected = self
                .selected_category
                .as_ref()
                .is_some_and(|name| name.eq_ignore_ascii_case(&entry.name));
            let display = label_for(&entry.name, &self.labels);
            let new_count = *new_counts
                .get(&entry.name.to_ascii_lowercase())
                .unwrap_or(&0);
            let name = entry.name.clone();
            let avatar_name = name.clone();
            let row_bg = if selected { active_bg } else { surface };
            list = list.child(
                div()
                    .id(SharedString::from(format!("cat-{}", entry.name)))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .w_full()
                    .px_2()
                    .py(px(6.0))
                    .rounded_md()
                    .bg(rgb(row_bg))
                    .cursor_pointer()
                    .when(!selected, |this| {
                        this.hover(move |style| style.bg(rgb(hover)))
                    })
                    .on_click(cx.listener(move |view, _, _window, cx| {
                        view.clear_query(_window, cx);
                        view.select_category(name.clone(), cx)
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .flex_1()
                            .min_w(px(0.0))
                            .child(
                                div()
                                    .id(format!("drag-avatar-{avatar_name}"))
                                    .on_drag_move(cx.listener(move |view, event, window, cx| {
                                        view.hover_drag_character(&avatar_name, event, window, cx);
                                    }))
                                    .flex_none()
                                    .child(self.character_avatar(&entry.name, &display, selected)),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(rgb(if selected { accent } else { text }))
                                    .font_weight(if selected {
                                        gpui_kit::FontWeight::SEMIBOLD
                                    } else {
                                        gpui_kit::FontWeight::NORMAL
                                    })
                                    .child(display),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .when(new_count > 0, |this| {
                                this.child(
                                    div()
                                        .px(px(4.0))
                                        .py(px(1.0))
                                        .rounded_sm()
                                        .bg(rgb(accent))
                                        .text_color(rgb(0xffffff))
                                        .text_xs()
                                        .child(SharedString::from(format!("+{new_count}"))),
                                )
                            })
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(muted))
                                    .child(SharedString::from(entry.mod_count.to_string())),
                            ),
                    ),
            );
        }
        sidebar.child(list).child(
            div().p_2().border_t_1().border_color(rgb(border)).child(
                div()
                    .id("open-pending")
                    .flex()
                    .items_center()
                    .justify_between()
                    .w_full()
                    .px_3()
                    .py(px(7.0))
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(border))
                    .text_xs()
                    .text_color(rgb(text))
                    .cursor_pointer()
                    .hover(move |style| style.bg(rgb(hover)))
                    .on_click(cx.listener(|view, _, _window, cx| view.open_pending(cx)))
                    .child("待添加角色")
                    .child(SharedString::from(format!("＋ {}", self.pending.len()))),
            ),
        )
    }

    pub(super) fn library_header(&self, width: f32, cx: &mut Context<Self>) -> Div {
        let title = if self.character_page {
            "角色图鉴".to_string()
        } else if let Some(name) = &self.selected_category {
            label_for(name, &self.labels)
        } else {
            match self.view {
                LibraryView::All => "全部模组",
                LibraryView::Enabled => "已开启",
                LibraryView::Disabled => "已关闭",
                LibraryView::Other => "未分类",
                LibraryView::MissingCover => "缺封面",
            }
            .to_string()
        };
        div()
            .flex()
            .flex_col()
            .gap_3()
            .px_5()
            .pt_4()
            .flex_shrink_0()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_xl()
                            .font_weight(FontWeight::BOLD)
                            .child(title),
                    )
                    .child(
                        self.top_button(
                            if self.character_page {
                                "返回模组库"
                            } else {
                                "角色图鉴"
                            }
                            .into(),
                            "cast".into(),
                            cx,
                            |v, w, cx| {
                                v.character_page = !v.character_page;
                                v.selected_category = None;
                                v.view = LibraryView::All;
                                v.clear_query(w, cx);
                                cx.notify();
                            },
                        ),
                    )
                    .when(!self.character_page && width >= 1120., |d| {
                        d.child(
                            self.top_button(
                                if self.details_open {
                                    "收起详情"
                                } else {
                                    "显示详情"
                                }
                                .into(),
                                "toggle-detail".into(),
                                cx,
                                |v, _, cx| {
                                    v.details_open = !v.details_open;
                                    cx.notify();
                                },
                            ),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div().flex_1().min_w_0().child(
                            Input::new(&self.search_input)
                                .cleanable(true)
                                .text_color(rgb(self.text()))
                                .bg(rgb(self.surface())),
                        ),
                    )
                    .child(
                        self.top_button(
                            if self.busy.contains("refresh") {
                                "扫描中"
                            } else {
                                "刷新"
                            }
                            .into(),
                            "refresh".into(),
                            cx,
                            |v, _, cx| v.refresh_library(cx),
                        ),
                    )
                    .when(!self.character_page && self.profile.is_some(), |bar| {
                        bar.child(
                            Switch::new("exclusive-character-mods")
                                .label("同角色互斥")
                                .tooltip("所有游戏共用。开启后，每个角色最多启用一个模组。")
                                .checked(self.profile.as_ref().is_some_and(|profile| {
                                    profile.exclusive_character_mods
                                }))
                                .disabled(!self.busy.is_empty())
                                .on_change(cx.listener(|view, checked, _window, cx| {
                                    view.set_mod_exclusivity(*checked, cx);
                                })),
                        )
                    }),
            )
    }

    fn render_overview(&self) -> gpui_kit::Div {
        let text = self.text();
        let muted = self.muted();
        let border = self.border();
        let bg = self.bg();
        let enabled = self.mods.iter().filter(|item| item.enabled).count();
        let stats = [
            ("Mod 总数", self.mods.len()),
            ("已开启", enabled),
            ("已关闭", self.mods.len().saturating_sub(enabled)),
            ("角色", self.characters.len()),
        ];
        let mut grid = div().flex().flex_wrap().gap_2();
        for (label, value) in stats {
            grid = grid.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .w(px(132.0))
                    .p_2()
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(border))
                    .bg(rgb(bg))
                    .child(
                        div()
                            .text_lg()
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                            .text_color(rgb(text))
                            .child(SharedString::from(value.to_string())),
                    )
                    .child(div().text_xs().text_color(rgb(muted)).child(label)),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .text_xs()
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .text_color(rgb(muted))
                    .child("库概览"),
            )
            .child(grid)
    }

    pub(super) fn render_detail(
        &self,
        selected: Option<ModInfo>,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Div {
        let accent = app::ACCENT_COLOR;
        let text = self.text();
        let muted = self.muted();
        let border = self.border();
        let surface = self.surface();
        let bg = self.bg();

        let detail_id = format!("detail-{:?}", selected.as_ref().map(|item| &item.id));
        let (header_status, header_color) = match &selected {
            Some(item) if item.enabled => ("已开启", 0x16a34a),
            Some(_) => ("已关闭", muted),
            None => ("未选择", muted),
        };
        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .h(px(42.0))
            .px_4()
            .border_b_1()
            .border_color(rgb(border))
            .child(
                div()
                    .text_sm()
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .text_color(rgb(text))
                    .child("Mod 详情"),
            )
            .child(
                div()
                    .px(px(6.0))
                    .py(px(2.0))
                    .rounded_sm()
                    .bg(rgb(bg))
                    .text_xs()
                    .text_color(rgb(header_color))
                    .child(header_status),
            );

        let mut body = div()
            .id("detail-scroll")
            .flex()
            .flex_col()
            .gap_3()
            .flex_1()
            .min_h(px(0.0))
            .overflow_y_scroll()
            .p_4()
            .pb(px(LAUNCH_CLEARANCE));

        if let Some(item) = selected {
            let enabled = item.enabled;
            let busy = self.busy.contains(&item.id);

            let character = label_for(&item.character, &self.labels);
            let source = item
                .host_url
                .as_deref()
                .map(app::source_label)
                .unwrap_or_else(|| "本地导入".to_string());
            let status_text = if busy {
                "处理中…".to_string()
            } else if enabled {
                "已开启".to_string()
            } else {
                "已关闭".to_string()
            };
            let id = item.id.clone();
            let cover = self.cover(&item, super::gallery::CoverStyle::Strip);
            body = body.child(
                div()
                    .relative()
                    .w_full()
                    .id("detail-photo")
                    .cursor_pointer()
                    .on_click(
                        cx.listener(move |view, _, w, cx| view.open_preview(id.clone(), w, cx)),
                    )
                    .h(px(168.0))
                    .flex_shrink_0()
                    .rounded_md()
                    .overflow_hidden()
                    .border_1()
                    .border_color(rgb(border))
                    .child(cover)
                    .child(
                        div()
                            .absolute()
                            .top(px(8.0))
                            .left(px(8.0))
                            .px(px(6.0))
                            .py(px(2.0))
                            .rounded_sm()
                            .bg(rgba(0x00000099))
                            .text_xs()
                            .text_color(rgb(0xffffff))
                            .child(SharedString::from(status_text.clone())),
                    ),
            );

            body = body.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_base()
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                            .text_color(rgb(text))
                            .child(SharedString::from(item.name.clone())),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(muted))
                                    .child(SharedString::from(character.clone())),
                            )
                            .child(div().w(px(3.0)).h(px(3.0)).rounded_full().bg(rgb(muted)))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(muted))
                                    .child(SharedString::from(source.clone())),
                            ),
                    ),
            );

            let toggle_item = item.clone();
            let primary_label = if busy {
                "处理中…".to_string()
            } else if enabled {
                "关闭 Mod".to_string()
            } else {
                "开启 Mod".to_string()
            };
            body = body.child(
                div()
                    .id("detail-toggle")
                    .flex()
                    .items_center()
                    .justify_center()
                    .w_full()
                    .h(px(34.0))
                    .rounded_md()
                    .bg(rgb(if busy {
                        muted
                    } else if enabled {
                        0xdc2626
                    } else {
                        accent
                    }))
                    .text_sm()
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .text_color(rgb(0xffffff))
                    .cursor_pointer()
                    .on_click(cx.listener(move |view, _, _window, cx| {
                        view.toggle_mod(toggle_item.clone(), cx);
                    }))
                    .child(SharedString::from(primary_label)),
            );

            let cover_item = item.clone();
            let folder_item = item.clone();
            let delete_item = item.clone();
            body = body.child(
                div()
                    .flex()
                    .gap_2()
                    .child(self.panel_button(
                        SharedString::from("粘贴封面"),
                        SharedString::from("detail-cover"),
                        false,
                        cx,
                        move |view, _window, cx| {
                            view.import_cover(cover_item.clone(), cx);
                        },
                    ))
                    .child(self.panel_button(
                        SharedString::from("目录"),
                        SharedString::from("detail-folder"),
                        false,
                        cx,
                        move |view, _window, cx| {
                            view.open_folder(folder_item.clone(), cx);
                        },
                    ))
                    .child(self.panel_button(
                        SharedString::from("删除"),
                        SharedString::from("detail-delete"),
                        true,
                        cx,
                        move |view, _window, cx| {
                            view.request_delete_mod(delete_item.clone(), cx);
                        },
                    )),
            );

            body = body.child(div().w_full().h(px(1.0)).bg(rgb(border)));

            let rows = [
                ("角色", character),
                (
                    "换装编号",
                    item.swapvar_id
                        .map(|id| format!("#{id}"))
                        .unwrap_or_else(|| "—".to_string()),
                ),
                ("状态", status_text),
                ("来源", source),
            ];
            let mut info = div().flex().flex_col().gap(px(2.0)).child(
                div()
                    .text_xs()
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .text_color(rgb(muted))
                    .child("属性"),
            );
            for (label, value) in rows {
                info = info.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .py(px(5.0))
                        .border_b_1()
                        .border_color(rgb(border))
                        .child(div().text_xs().text_color(rgb(muted)).child(label))
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(text))
                                .child(SharedString::from(value)),
                        ),
                );
            }
            body = body.child(info);

            body = body.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(div().text_xs().text_color(rgb(muted)).child("库内标识"))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(text))
                                    .child(SharedString::from(item.id.clone())),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(div().text_xs().text_color(rgb(muted)).child("源目录"))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(muted))
                                    .child(SharedString::from(item.source.clone())),
                            ),
                    ),
            );
        } else {
            body = body.child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .h(px(180.0))
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(border))
                    .bg(rgb(bg))
                    .child(div().text_sm().text_color(rgb(text)).child("未选择 Mod"))
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(muted))
                            .child("点击卡片名称查看大图"),
                    ),
            );
        }
        body = body.child(self.render_overview());

        div()
            .flex()
            .flex_col()
            .w(px(DETAIL_WIDTH))
            .flex_shrink_0()
            .h_full()
            .bg(rgb(surface))
            .border_l_1()
            .border_color(rgb(border))
            .child(header)
            .child(
                EffectTransition::new(Duration::from_millis(220))
                    .slide_x(px(16.0), px(0.0))
                    .fade(0.25, 1.0)
                    .apply(body, detail_id),
            )
    }
}
