use super::*;
use gpui_kit::{AnyElement, Stateful, uniform_list};
use std::ops::Range;

const GAP: f32 = 12.0;
const PAD: f32 = 20.0;

// Unit step of an underdamped spring, with zero initial velocity.
fn spring(t: f32) -> f32 {
    let phase = 12.0 * t;
    1.0 - (-10.0 * t).exp() * (phase.cos() + (10.0 / 12.0) * phase.sin())
}

fn cover_motion(t: f32, enabled: bool) -> f32 {
    // Press down, then release the spring. Closing has a longer, heavier press.
    let (press, depth) = if enabled { (0.14, 1.25) } else { (0.22, 1.8) };
    if t < press {
        let x = t / press;
        return depth * x * x * (3.0 - 2.0 * x);
    }
    depth * (1.0 - spring((t - press) / (1.0 - press)))
}

fn grid_size(width: f32, minimum: f32) -> (usize, f32) {
    let available = width - PAD * 2.0;
    let columns = ((available + GAP) / (minimum + GAP)).floor().max(1.) as usize;
    (columns, ((available + GAP) / columns as f32 - GAP).floor())
}

fn stagger(card: impl IntoElement + Styled + 'static, index: usize) -> AnyElement {
    if index >= 10 {
        return card.into_any_element();
    }
    let delay = index as f32 * 22.;
    let duration = 270. + delay;
    card.with_animation(
        ("stagger", index),
        Animation::new(Duration::from_millis(duration as u64)),
        move |card, t| {
            let progress = ease_out_cubic((t * duration - delay) / 270.);
            card.relative()
                .top(px((1. - progress) * 18.))
                .opacity(progress)
        },
    )
    .into_any_element()
}

#[derive(Clone, Copy)]
pub(super) enum CoverStyle {
    Poster,
    Thumb,
    Strip,
    Preview,
}

fn placeholder(character: &str, display: &str, style: CoverStyle) -> Div {
    let compact = matches!(style, CoverStyle::Thumb);
    let large = matches!(style, CoverStyle::Preview);
    div()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_1()
        .bg(rgb(if large { 0x222839 } else { 0xeaf2ff }))
        .child(
            div()
                .text_color(rgb(if large { 0xffffff } else { app::ACCENT_COLOR }))
                .font_weight(FontWeight::BOLD)
                .text_size(px(if compact {
                    21.
                } else if large {
                    84.
                } else {
                    40.
                }))
                .child(display.chars().next().unwrap_or('·').to_string()),
        )
        .when(!compact && !character.eq_ignore_ascii_case("other"), |d| {
            d.child(
                div()
                    .max_w_full()
                    .px_3()
                    .truncate()
                    .text_xs()
                    .text_color(rgba(if large { 0xffffffb8 } else { 0x597195ff }))
                    .child(character.to_uppercase()),
            )
        })
}

impl AppView {
    pub(super) fn library(
        &self,
        width: f32,
        launch_over_grid: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut page = div().flex().flex_col().flex_1().min_h_0().overflow_hidden();
        if self.character_page {
            return page.child(self.characters_page(width, cx));
        }
        let matches = app::visible_mods(
            &self.mods,
            self.selected_category.as_deref(),
            LibraryView::All,
            self.sort,
            &self.search,
            &self.labels,
        );
        page = page.child(self.toolbar(&matches, width, cx));
        let accent = self.accent();
        let target = self
            .selected_category
            .as_deref()
            .unwrap_or(mods_core::OTHER_CHARACTER);
        let drop_area = div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .id("mod-drop-area")
            .on_drop(cx.listener(|view, paths: &ExternalPaths, window, cx| {
                view.file_drag = false;
                view.drag_character = None;
                if !view.modal_config
                    && !view.modal_pending
                    && view.confirm.is_none()
                    && view.selected_mod_id.is_none()
                {
                    view.clear_query(window, cx);
                    view.view = LibraryView::All;
                    view.import_dropped_mods(paths.paths().to_vec(), cx);
                }
                cx.notify();
            }));
        let show_drop_hint = self.file_drag
            && cx.has_active_drag()
            && !self.modal_config
            && !self.modal_pending
            && self.confirm.is_none()
            && self.selected_mod_id.is_none();
        let wrap_cards = |cards: AnyElement| {
            drop_area.child(cards).when(show_drop_hint, |area| {
                area.child(
                    div()
                        .absolute()
                        .inset_0()
                        .border_2()
                        .border_color(rgb(accent))
                        .rounded_lg()
                        .flex()
                        .justify_center()
                        .items_end()
                        .pb_5()
                        .child(
                            div()
                                .rounded_md()
                                .px_3()
                                .py_2()
                                .bg(rgb(self.surface()))
                                .text_color(rgb(accent))
                                .shadow_lg()
                                .child(format!(
                                    "松开以导入模组到 {}",
                                    label_for(target, &self.labels)
                                )),
                        ),
                )
            })
        };
        let visible: Vec<_> = matches
            .into_iter()
            .filter(|item| self.view.matches(item))
            .cloned()
            .collect();
        if visible.is_empty() {
            let empty = self.empty_state(cx).into_any_element();
            return page.child(wrap_cards(empty));
        }
        let (columns, card_width) = if self.list_mode {
            (1, width - 2. * PAD)
        } else {
            grid_size(width, 200.)
        };
        let cover_height = (card_width * 0.78).clamp(155., 218.).floor();
        let row_height = if self.list_mode {
            84.
        } else {
            cover_height + 86.
        };
        let key = format!(
            "mods-{}-{:?}-{:?}-{:?}-{}-{}",
            self.profile_epoch,
            self.selected_category,
            self.view,
            self.sort,
            self.list_mode,
            self.search
        );
        let cards = uniform_list(
            key,
            visible.len().div_ceil(columns),
            cx.processor(move |view, range: Range<usize>, _, cx| {
                range
                    .map(|row| {
                        let mut line = div().flex().gap(px(GAP)).px(px(PAD)).h(px(row_height));
                        let first = row * columns;
                        for (offset, item) in visible[first..(first + columns).min(visible.len())]
                            .iter()
                            .enumerate()
                        {
                            if item.has_cover {
                                view.load_cover(item.id.clone(), cx);
                            }
                            let card = if view.list_mode {
                                view.list_row(item, width, cx).into_any_element()
                            } else {
                                view.poster(item, card_width, cover_height, cx)
                                    .into_any_element()
                            };
                            let card = div().w(px(card_width)).child(card);
                            line = line.child(if view.search.is_empty() {
                                stagger(card, first + offset)
                            } else {
                                card.into_any_element()
                            });
                        }
                        line
                    })
                    .collect()
            }),
        )
        .flex_1()
        .min_h_0()
        .w_full()
        .when(launch_over_grid, |list| list.pb(px(LAUNCH_CLEARANCE)))
        .into_any_element();
        page.child(wrap_cards(cards))
    }

    fn toolbar(&self, matches: &[&ModInfo], width: f32, cx: &mut Context<Self>) -> Div {
        let mut toolbar = div()
            .flex()
            .items_center()
            .gap_1()
            .px(px(PAD))
            .h(px(54.))
            .flex_shrink_0();
        let hover = self.hover_bg();
        let muted = self.muted();
        if let Some(category) = &self.selected_category
            && self.sidebar_collapsed
        {
            toolbar = toolbar.child(
                div()
                    .id("back-to-cast")
                    .flex()
                    .items_center()
                    .gap_1()
                    .cursor_pointer()
                    .rounded_lg()
                    .h(px(34.))
                    .px_2()
                    .max_w(px(164.))
                    .mr_2()
                    .text_sm()
                    .hover(move |s| s.bg(rgb(hover)))
                    .child(icon("arrow-left", 16., self.text()))
                    .child(div().truncate().child(label_for(category, &self.labels)))
                    .on_click(cx.listener(|view, _, window, cx| {
                        view.character_page = true;
                        view.selected_category = None;
                        view.view = LibraryView::All;
                        view.clear_query(window, cx);
                        cx.notify();
                    })),
            );
        }
        for (view, label) in [
            (LibraryView::All, "全部"),
            (LibraryView::Enabled, "已开启"),
            (LibraryView::Disabled, "已关闭"),
            (LibraryView::Other, "未分类"),
            (LibraryView::MissingCover, "缺封面"),
        ] {
            if !self.sidebar_collapsed && self.selected_category.is_none() {
                continue;
            }
            let count = matches.iter().filter(|item| view.matches(item)).count();
            if view == LibraryView::Other && self.selected_category.is_some() {
                continue;
            }
            let active = view == self.view;
            toolbar = toolbar.child(
                div()
                    .id(format!("filter-{view:?}"))
                    .flex()
                    .gap_1()
                    .items_center()
                    .px(px(if width < 700. { 3. } else { 7. }))
                    .h(px(34.))
                    .rounded_full()
                    .text_sm()
                    .cursor_pointer()
                    .text_color(rgb(if active { self.accent() } else { muted }))
                    .when(active, |d| {
                        d.bg(rgb(self.active_bg()))
                            .font_weight(FontWeight::SEMIBOLD)
                    })
                    .when(!active, |d| d.hover(move |s| s.bg(rgb(hover))))
                    .child(label)
                    .when(width > 730., |d| {
                        d.child(div().text_xs().opacity(0.8).child(count.to_string()))
                    })
                    .on_click(cx.listener(move |v, _, _, cx| v.select_view(view, cx))),
            );
        }
        if !self.sidebar_collapsed && self.selected_category.is_none() {
            toolbar = toolbar.child(div().text_xs().text_color(rgb(muted)).child(format!(
                "显示 {} / {}",
                matches.iter().filter(|m| self.view.matches(m)).count(),
                self.mods.len()
            )));
        }
        toolbar = toolbar
            .child(div().flex_1())
            .child(icon("arrow-up-down", 15., muted));
        for (sort, label) in [
            (SortMode::Character, "角色"),
            (SortMode::Name, "名称"),
            (SortMode::Swapvar, "编号"),
        ] {
            let active = self.sort == sort;
            toolbar = toolbar.child(
                div()
                    .id(format!("sort-{sort:?}"))
                    .cursor_pointer()
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .text_sm()
                    .text_color(rgb(if active { self.accent() } else { muted }))
                    .hover(move |s| s.bg(rgb(hover)))
                    .child(label)
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.sort = sort;
                        cx.notify();
                    })),
            );
        }
        let mut modes = div()
            .ml_3()
            .p_1()
            .flex()
            .bg(rgb(self.surface()))
            .rounded_lg()
            .border_1()
            .border_color(rgb(self.border()));
        for (list, glyph) in [(false, "layout-grid"), (true, "list")] {
            let active = list == self.list_mode;
            modes = modes.child(
                div()
                    .id(glyph)
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(px(34.))
                    .h(px(26.))
                    .rounded_md()
                    .when(active, |d| d.bg(rgb(self.active_bg())))
                    .when(!active, |d| d.hover(move |s| s.bg(rgb(hover))))
                    .child(icon(glyph, 16., if active { self.accent() } else { muted }))
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.list_mode = list;
                        cx.notify();
                    })),
            );
        }
        toolbar.child(modes)
    }

    fn empty_state(&self, cx: &mut Context<Self>) -> Div {
        let filtered = !self.search.is_empty()
            || self.selected_category.is_some()
            || self.view != LibraryView::All;
        div()
            .flex()
            .flex_1()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_3()
            .child(icon(
                if filtered { "search" } else { "folder-open" },
                38.,
                self.muted(),
            ))
            .child(if filtered {
                "没有符合条件的结果"
            } else if self.busy.contains("refresh") {
                "正在扫描模组库…"
            } else {
                "模组库为空"
            })
            .child(
                self.top_button(
                    if filtered {
                        "清除筛选"
                    } else {
                        "配置游戏目录"
                    }
                    .into(),
                    "empty-action".into(),
                    cx,
                    move |v, w, cx| {
                        if filtered {
                            v.selected_category = None;
                            v.clear_query(w, cx);
                            v.select_view(LibraryView::All, cx)
                        } else {
                            v.open_config(w, cx)
                        }
                    },
                ),
            )
    }

    pub(super) fn cover(&self, item: &ModInfo, style: CoverStyle) -> Div {
        if let Some(image) = self.covers.get(&item.id) {
            let photo = img(image.clone())
                .size_full()
                .when(matches!(style, CoverStyle::Poster), |d| d.rounded_t(px(9.)))
                .when(matches!(style, CoverStyle::Thumb), |d| d.rounded_lg())
                .object_fit(if matches!(style, CoverStyle::Preview) {
                    gpui_kit::ObjectFit::Contain
                } else {
                    gpui_kit::ObjectFit::Cover
                });
            return div().size_full().child(enter(
                div().size_full().child(photo),
                format!("image-{}", item.id),
                200,
                0.,
            ));
        }
        let display = label_for(&item.character, &self.labels);
        placeholder(&item.character, &display, style).when(
            matches!(style, CoverStyle::Preview),
            |d| {
                d.child(div().text_sm().text_color(rgb(0xffffff)).child(
                    if self.failed_covers.contains(&item.id) {
                        "读取失败，可从剪贴板替换封面"
                    } else if item.has_cover {
                        "加载中…"
                    } else {
                        "从剪贴板粘贴图片作为封面"
                    },
                ))
            },
        )
    }

    fn toggle_switch(&self, item: &ModInfo, cx: &mut Context<Self>) -> Stateful<Div> {
        let enabled = item.enabled;
        let busy = self.busy.contains(&item.id);
        let progress = self.toggle_progress(item).map(spring).unwrap_or(1.);
        let position = if enabled { progress } else { 1. - progress };
        let stretch = if busy {
            3.0
        } else {
            4.0 * (1.0 - (2.0 * position - 1.0).abs()).max(0.0)
        };
        let target = item.clone();
        let track = div()
            .relative()
            .w(px(38.))
            .h(px(22.))
            .rounded_full()
            .bg(rgb(if enabled {
                0x25bd83
            } else if self.theme_dark {
                0x454955
            } else {
                0xb7bdc6
            }))
            .child(
                div()
                    .absolute()
                    .w(px(16. + stretch))
                    .h(px(16. - stretch * 0.5))
                    .rounded_full()
                    .top(px(3. + stretch * 0.25))
                    .left(px(3. + (16. - stretch) * position))
                    .bg(rgb(0xffffff)),
            );
        div()
            .id(format!("switch-{}", item.id))
            .cursor_pointer()
            .flex()
            .flex_shrink_0()
            .items_center()
            .justify_center()
            .w(px(42.))
            .h(px(36.))
            .on_click(cx.listener(move |v, _, _, cx| {
                cx.stop_propagation();
                v.toggle_mod(target.clone(), cx)
            }))
            .child(track)
    }

    fn toggle_progress(&self, item: &ModInfo) -> Option<f32> {
        self.toggle_feedback
            .get(&item.id)
            .filter(|(state, _)| *state == item.enabled)
            .map(|(_, start)| {
                (start.elapsed().as_secs_f32() / TOGGLE_DURATION.as_secs_f32()).min(1.)
            })
    }

    fn poster(
        &self,
        item: &ModInfo,
        width: f32,
        height: f32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let preview_id = item.id.clone();
        let toggle_item = item.clone();
        let hover = self.hover_bg();
        let motion = self
            .toggle_progress(item)
            .map(|t| cover_motion(t, item.enabled))
            .unwrap_or(0.);
        // Extend beyond the clip on both axes, including during spring overshoot.
        let bleed = motion.abs();
        let shift = if item.enabled { -motion } else { motion };
        let mut image = div()
            .id("cover")
            .relative()
            .w_full()
            .h(px(height))
            .flex_shrink_0()
            .rounded_t(px(9.))
            .overflow_hidden()
            .cursor_pointer()
            .on_click(cx.listener(move |v, _, _, cx| v.toggle_mod(toggle_item.clone(), cx)))
            .child(
                // Only the picture moves. Keep the hit area and status badge stationary.
                div()
                    .absolute()
                    .left(px(-bleed))
                    .right(px(-bleed))
                    .top(px(shift - bleed))
                    .bottom(px(-shift - bleed))
                    .child(
                        self.cover(item, CoverStyle::Poster)
                            .when(!item.enabled, |cover| cover.opacity(0.68)),
                    ),
            )
            .bg(rgb(0x20252e))
            .child(
                div()
                    .absolute()
                    .top_2()
                    .left_2()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .bg(rgba(if item.enabled { 0x08794bf5 } else { 0x343b47eb }))
                            .text_color(rgb(0xffffff))
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(icon(
                                if item.enabled {
                                    "circle-check"
                                } else {
                                    "circle-off"
                                },
                                14.,
                                0xffffff,
                            ))
                            .child(if item.enabled {
                                "已开启"
                            } else {
                                "已关闭"
                            }),
                    )
                    .when(self.new_mod_ids.contains(&item.id), |d| {
                        d.child(
                            div()
                                .rounded_md()
                                .px_2()
                                .py_1()
                                .bg(rgb(app::ACCENT_COLOR))
                                .text_color(rgb(0xffffff))
                                .text_xs()
                                .child("新增"),
                        )
                    }),
            );
        if let Some(framework) = item.framework {
            let (label, color) = match framework {
                mods_core::Framework::Eff => ("EFF", 0x6741c9f5),
                mods_core::Framework::Efmi => ("EFMI", 0x155e9df5),
            };
            image = image.child(
                div()
                    .absolute()
                    .top_2()
                    .right_2()
                    .rounded_md()
                    .px_2()
                    .py_1()
                    .bg(rgba(color))
                    .text_color(rgb(0xffffff))
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(label),
            );
        }
        if !item.has_cover {
            let paste = item.clone();
            image = image.child(
                div()
                    .id("add-cover")
                    .absolute()
                    .right_3()
                    .top(px(if item.framework.is_some() { 40. } else { 12. }))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .size(px(32.))
                    .bg(rgba(0x101217aa))
                    .hover(|s| s.bg(rgb(0x101217)))
                    .child(icon("image-plus", 16., 0xffffff))
                    .on_click(cx.listener(move |view, _, _, cx| {
                        cx.stop_propagation();
                        view.import_cover(paste.clone(), cx);
                    })),
            );
        }
        div()
            .id(format!("poster-{}", item.id))
            .flex()
            .flex_col()
            .w(px(width))
            .h(px(height + 70.))
            .border_1()
            .border_color(rgb(if item.enabled {
                0x1eaf74
            } else {
                self.border()
            }))
            .rounded(px(9.))
            .overflow_hidden()
            .bg(rgb(if !item.enabled {
                self.surface()
            } else if self.theme_dark {
                0x152e27
            } else {
                0xedfbf4
            }))
            .hover(|style| style.shadow_md())
            .child(image)
            .child(
                div()
                    .id("open-preview")
                    .rounded_b(px(9.))
                    .flex()
                    .items_center()
                    .gap_2()
                    .flex_1()
                    .w_full()
                    .px_3()
                    .cursor_pointer()
                    .hover(move |s| s.bg(rgb(hover)))
                    .on_click(
                        cx.listener(move |v, _, w, cx| v.open_preview(preview_id.clone(), w, cx)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .truncate()
                                    .child(item.name.clone()),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .text_xs()
                                    .text_color(rgb(self.muted()))
                                    .child(
                                        div()
                                            .truncate()
                                            .child(label_for(&item.character, &self.labels)),
                                    )
                                    .child(icon(
                                        "arrow-up-right",
                                        13.,
                                        if self.inspected_id.as_ref() == Some(&item.id) {
                                            self.accent()
                                        } else {
                                            self.muted()
                                        },
                                    )),
                            ),
                    )
                    .child(self.toggle_switch(item, cx)),
            )
    }

    fn list_row(&self, item: &ModInfo, width: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let id = item.id.clone();
        let hover = self.hover_bg();
        div()
            .id(format!("row-{id}"))
            .h(px(74.))
            .w_full()
            .flex()
            .gap_4()
            .items_center()
            .px_3()
            .rounded(px(12.))
            .bg(rgb(self.surface()))
            .cursor_pointer()
            .hover(move |s| s.bg(rgb(hover)))
            .on_click(cx.listener(move |v, _, w, cx| v.open_preview(id.clone(), w, cx)))
            .child(
                div()
                    .size(px(54.))
                    .rounded_lg()
                    .overflow_hidden()
                    .child(self.cover(item, CoverStyle::Thumb)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .truncate()
                    .child(item.name.clone()),
            )
            .child(
                div()
                    .w(px(135.))
                    .text_sm()
                    .truncate()
                    .child(label_for(&item.character, &self.labels)),
            )
            .when(width > 860., |row| {
                row.child(
                    div()
                        .w(px(120.))
                        .text_xs()
                        .text_color(rgb(self.muted()))
                        .child(
                            item.swapvar_id
                                .map(|n| format!("#{n}"))
                                .unwrap_or_else(|| "无编号".into()),
                        ),
                )
                .child(
                    div()
                        .w(px(130.))
                        .text_xs()
                        .text_color(rgb(self.muted()))
                        .truncate()
                        .child(
                            item.host_url
                                .as_deref()
                                .map(app::source_label)
                                .unwrap_or_else(|| "本地导入".into()),
                        ),
                )
            })
            .child(
                div()
                    .text_sm()
                    .text_color(rgb(if item.enabled {
                        if self.theme_dark { GREEN } else { 0x108555 }
                    } else {
                        self.muted()
                    }))
                    .child(if item.enabled {
                        "已开启"
                    } else {
                        "已关闭"
                    }),
            )
            .child(self.toggle_switch(item, cx))
            .child(icon("chevron-right", 16., self.muted()))
    }

    fn characters_page(&self, width: f32, cx: &mut Context<Self>) -> Div {
        let query = self.search.trim().to_lowercase();
        let entries: Vec<_> = self
            .entries()
            .into_iter()
            .filter(|e| {
                query.is_empty()
                    || e.name.to_lowercase().contains(&query)
                    || label_for(&e.name, &self.labels)
                        .to_lowercase()
                        .contains(&query)
            })
            .collect();
        let (columns, card_width) = grid_size(width, 250.);
        let new_counts = app::new_mod_counts(&self.mods, &self.new_mod_ids);
        let heading = div()
            .flex()
            .items_center()
            .justify_between()
            .px(px(PAD))
            .h(px(74.))
            .flex_shrink_0()
            .child(
                div()
                    .text_lg()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(format!("角色图鉴   {}", entries.len())),
            )
            .child(
                self.tool("add-character", "plus", "添加角色", cx, |v, _, cx| {
                    v.open_pending(cx)
                }),
            );
        let page = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .child(heading);
        if entries.is_empty() {
            return page.child(self.empty_state(cx));
        }
        page.child(
            uniform_list(
                format!("characters-{}-{}", self.profile_epoch, self.search),
                entries.len().div_ceil(columns),
                cx.processor(move |view, range: Range<usize>, _, cx| {
                    range
                        .map(|row| {
                            let first = row * columns;
                            let mut line = div().flex().gap(px(GAP)).px(px(PAD)).h(px(228.));
                            for (offset, entry) in entries
                                [first..(first + columns).min(entries.len())]
                                .iter()
                                .enumerate()
                            {
                                let added = new_counts
                                    .get(&entry.name.to_ascii_lowercase())
                                    .copied()
                                    .unwrap_or_default();
                                let tile = view.character_tile(entry, card_width, added, cx);
                                line = line.child(stagger(tile, first + offset));
                            }
                            line
                        })
                        .collect()
                }),
            )
            .flex_1()
            .min_h_0()
            .w_full()
            .pb(px(LAUNCH_CLEARANCE)),
        )
    }

    fn character_tile(
        &mut self,
        entry: &CategoryEntry,
        width: f32,
        added: usize,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let name = entry.name.clone();
        let drag_name = name.clone();
        let display = label_for(&name, &self.labels);
        let mut enabled = 0;
        let mut covers = Vec::new();
        for item in self
            .mods
            .iter()
            .filter(|m| m.character.eq_ignore_ascii_case(&name))
        {
            enabled += usize::from(item.enabled);
            if covers.len() < 3 && item.has_cover {
                covers.push(item.clone());
            }
        }
        let mut strip = div()
            .flex()
            .items_center()
            .justify_center()
            .h(px(142.))
            .w_full()
            .gap(px(3.))
            .rounded_t(px(9.));
        if covers.is_empty() {
            strip = strip.child(placeholder(&name, &display, CoverStyle::Strip));
        }
        for item in covers {
            self.load_cover(item.id.clone(), cx);
            strip = strip.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(self.cover(&item, CoverStyle::Strip)),
            );
        }
        let hover = self.hover_bg();
        div()
            .id(format!("cast-{name}"))
            .on_drag_move(cx.listener(move |view, event, window, cx| {
                view.hover_drag_character(&drag_name, event, window, cx);
            }))
            .flex()
            .flex_col()
            .rounded(px(9.))
            .overflow_hidden()
            .bg(rgb(self.surface()))
            .h(px(212.))
            .w(px(width))
            .cursor_pointer()
            .hover(move |s| s.bg(rgb(hover)))
            .child(strip)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .items_center()
                    .px_4()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(display),
                            )
                            .child(div().text_xs().text_color(rgb(self.muted())).child(format!(
                                "{} 个模组  ·  {} 已开启",
                                entry.mod_count, enabled
                            ))),
                    )
                    .when(added > 0, |row| {
                        row.child(
                            div()
                                .text_xs()
                                .text_color(rgb(self.accent()))
                                .child(format!("+{added}")),
                        )
                    })
                    .child(icon("arrow-right", 18., self.accent())),
            )
            .on_click(cx.listener(move |v, _, w, cx| {
                v.clear_query(w, cx);
                v.select_category(name.clone(), cx);
            }))
    }
}
