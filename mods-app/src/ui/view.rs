use super::{
    AppView, BG, BORDER, ConfirmAction, DARK_BG, DARK_BORDER, DARK_MUTED, DARK_SURFACE, DARK_TEXT,
    MUTED, SURFACE, TEXT,
};
use crate::app::{self, CategoryEntry, LibraryView, SortMode, label_for};
use gpui_kit::base::animation::ease_out_cubic;
use gpui_kit::component::input::Input;
use gpui_kit::prelude::*;
use gpui_kit::{
    Animation, AnimationExt, Context, Div, DragMoveEvent, ElementId, ExternalPaths, FontWeight,
    Render, SharedString, Window, WindowControlArea, div, img, px, rgb, rgba, svg,
};
use mods_core::ModInfo;
use std::time::Duration;

mod avatars;
mod gallery;
mod preview;
mod shell;

const SIDEBAR_WIDTH: f32 = 222.;
const DETAIL_WIDTH: f32 = 312.;
const LAUNCH_CLEARANCE: f32 = 80.;
const BLUE: u32 = 0x83b5ff;
const GREEN: u32 = 0x52e4a1;

fn icon(name: &'static str, size: f32, color: u32) -> impl IntoElement {
    svg()
        .path(format!("icons/{name}.svg"))
        .size(px(size))
        .flex_shrink_0()
        .text_color(rgb(color))
}

const TOGGLE_DURATION: Duration = Duration::from_millis(460);

impl AppView {
    fn hover_drag_character(
        &mut self,
        name: &str,
        event: &DragMoveEvent<ExternalPaths>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pending = self.drag_character.as_ref().map(|(name, _)| name.as_str());
        if !event.bounds.contains(&event.event.position) {
            if pending == Some(name) {
                self.drag_character = None;
            }
            return;
        }
        if self.modal_config
            || self.modal_pending
            || self.confirm.is_some()
            || self.selected_mod_id.is_some()
            || pending == Some(name)
            || self.selected_category.as_deref() == Some(name)
        {
            return;
        }
        let target = name.to_string();
        let bounds = event.bounds;
        let timer = cx.background_executor().timer(Duration::from_millis(550));
        let task = cx.spawn_in(window, async move |this, cx| {
            timer.await;
            let _ = cx.update(|window, cx| {
                if cx.has_active_drag()
                    && bounds.contains(&window.mouse_position())
                    && let Some(view) = this.upgrade()
                {
                    view.update(cx, |view, cx| {
                        view.clear_query(window, cx);
                        view.select_category(target, cx);
                    });
                }
            });
        });
        self.drag_character = Some((name.to_string(), task));
    }
}

fn enter(
    element: impl IntoElement + Styled + 'static,
    id: impl Into<ElementId>,
    duration_ms: u64,
    offset_y: f32,
) -> impl IntoElement {
    element.with_animation(
        id,
        Animation::new(Duration::from_millis(duration_ms)).with_easing(ease_out_cubic),
        move |element, progress| {
            element
                .relative()
                .top(px(offset_y * (1.0 - progress)))
                .opacity(progress)
        },
    )
}

impl AppView {
    pub fn entries(&self) -> Vec<CategoryEntry> {
        app::category_entries(&self.characters, &self.mods, &self.labels)
    }

    fn visible_mods(&self) -> Vec<&ModInfo> {
        app::visible_mods(
            &self.mods,
            self.selected_category.as_deref(),
            self.view,
            self.sort,
            &self.search,
            &self.labels,
        )
    }

    fn bg(&self) -> u32 {
        if self.theme_dark { DARK_BG } else { BG }
    }
    fn surface(&self) -> u32 {
        if self.theme_dark {
            DARK_SURFACE
        } else {
            SURFACE
        }
    }
    fn text(&self) -> u32 {
        if self.theme_dark { DARK_TEXT } else { TEXT }
    }
    fn muted(&self) -> u32 {
        if self.theme_dark { DARK_MUTED } else { MUTED }
    }
    fn border(&self) -> u32 {
        if self.theme_dark { DARK_BORDER } else { BORDER }
    }

    fn active_bg(&self) -> u32 {
        if self.theme_dark {
            0x2b2f45
        } else {
            app::ACCENT_PALE
        }
    }

    fn hover_bg(&self) -> u32 {
        if self.theme_dark { 0x25272e } else { 0xf1f3f6 }
    }

    fn accent(&self) -> u32 {
        if self.theme_dark {
            BLUE
        } else {
            app::ACCENT_COLOR
        }
    }

    fn clear_query(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search_input
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.search.clear();
    }

    fn tool(
        &self,
        id: &'static str,
        glyph: &'static str,
        label: &'static str,
        cx: &mut Context<Self>,
        handler: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> gpui_kit::Stateful<Div> {
        let hover = self.hover_bg();
        div()
            .id(id)
            .flex()
            .items_center()
            .justify_center()
            .gap_2()
            .h(px(34.))
            .px_2()
            .rounded_lg()
            .cursor_pointer()
            .text_sm()
            .text_color(rgb(self.muted()))
            .hover(move |s| s.bg(rgb(hover)))
            .active(|s| s.opacity(0.65))
            .on_click(cx.listener(move |view, _, window, cx| handler(view, window, cx)))
            .child(icon(glyph, 17., self.muted()))
            .when(!label.is_empty(), |d| d.child(label))
    }

    fn top_button(
        &self,
        label: SharedString,
        id: SharedString,
        cx: &mut Context<Self>,
        handler: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        let border = self.border();
        let muted = self.muted();
        let hover = self.hover_bg();
        let pressed = self.active_bg();
        div()
            .id(id)
            .flex()
            .items_center()
            .h(px(32.0))
            .px_3()
            .rounded_md()
            .border_1()
            .border_color(rgb(border))
            .text_xs()
            .text_color(rgb(muted))
            .cursor_pointer()
            .hover(move |style| style.bg(rgb(hover)))
            .active(move |style| style.bg(rgb(pressed)))
            .on_click(cx.listener(move |view, _, window, cx| handler(view, window, cx)))
            .child(label)
    }

    fn render_config_modal(&self, cx: &mut Context<Self>) -> gpui_kit::Div {
        let text = self.text();
        let muted = self.muted();
        let border = self.border();
        let surface = self.surface();
        let labels = [
            "游戏名",
            "3DMigoto 根目录",
            "Mods 目录",
            "Mod 库目录",
            "前进键",
        ];
        let mut form = div()
            .flex()
            .flex_col()
            .gap_3()
            .w(px(520.0))
            .p_5()
            .rounded(px(16.0))
            .border_1()
            .border_color(rgb(border))
            .bg(rgb(surface));
        form = form.child(
            div()
                .flex()
                .justify_between()
                .items_center()
                .child(div().text_lg().text_color(rgb(text)).child("游戏配置"))
                .child(
                    div()
                        .id("config-close")
                        .px_1()
                        .text_color(rgb(muted))
                        .cursor_pointer()
                        .on_click(cx.listener(|view, _, _window, cx| view.close_config(cx)))
                        .child("×"),
                ),
        );
        if let Some(fields) = &self.config_fields {
            for (index, label) in labels.iter().enumerate() {
                form = form.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(div().text_xs().text_color(rgb(muted)).child(*label))
                        .child(
                            Input::new(&fields[index])
                                .text_color(rgb(text))
                                .bg(rgb(self.bg())),
                        ),
                );
            }
        }
        form = form.child(
            div()
                .flex()
                .justify_end()
                .gap_2()
                .child(self.top_button(
                    SharedString::from("取消"),
                    SharedString::from("config-cancel"),
                    cx,
                    |view, _window, cx| {
                        view.close_config(cx);
                    },
                ))
                .child(
                    div()
                        .id("config-save")
                        .px_3()
                        .py_1()
                        .rounded_md()
                        .bg(rgb(app::ACCENT_COLOR))
                        .text_color(rgb(0xffffff))
                        .text_sm()
                        .cursor_pointer()
                        .on_click(cx.listener(|view, _, _window, cx| view.save_config(cx)))
                        .child("保存"),
                ),
        );
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .occlude()
            .bg(rgba(0x050609aa))
            .child(enter(form, "config-enter", 200, 8.0))
    }

    fn render_pending_modal(&self, cx: &mut Context<Self>) -> gpui_kit::Div {
        let text = self.text();
        let muted = self.muted();
        let border = self.border();
        let surface = self.surface();
        let mut panel = div()
            .flex()
            .flex_col()
            .gap_3()
            .w(px(520.0))
            .max_h(px(560.0))
            .p_5()
            .rounded(px(16.0))
            .border_1()
            .border_color(rgb(border))
            .bg(rgb(surface))
            .id("pending-panel")
            .overflow_y_scroll();

        panel = panel.child(
            div()
                .flex()
                .justify_between()
                .items_center()
                .child(div().text_lg().text_color(rgb(text)).child("角色管理"))
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .items_center()
                        .child(self.top_button(
                            SharedString::from("刷新 Wiki"),
                            SharedString::from("wiki-refresh"),
                            cx,
                            |view, _window, cx| {
                                view.refresh_wiki(cx);
                            },
                        ))
                        .child(
                            div()
                                .id("pending-close-top")
                                .px_1()
                                .text_color(rgb(muted))
                                .cursor_pointer()
                                .on_click(
                                    cx.listener(|view, _, _window, cx| view.close_pending(cx)),
                                )
                                .child("×"),
                        ),
                ),
        );

        let mut list = div().flex().flex_col().gap_1();
        for character in &self.pending {
            let name = character.name.clone();
            let display = if character.cn_name.trim().is_empty() {
                character.name.clone()
            } else {
                format!("{}（{}）", character.cn_name, character.name)
            };
            list = list.child(
                div()
                    .id(SharedString::from(format!("pending-{}", character.name)))
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(self.character_avatar(&character.name, &display, false))
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(border))
                    .text_sm()
                    .text_color(rgb(text))
                    .cursor_pointer()
                    .on_click(cx.listener(move |view, _, _window, cx| {
                        view.create_character(name.clone(), cx);
                    }))
                    .child(div().flex_1().min_w(px(0.)).child(display))
                    .child(SharedString::from("添加")),
            );
        }
        if self.pending.is_empty() {
            list = list.child(
                div()
                    .text_sm()
                    .text_color(rgb(muted))
                    .child("没有待添加角色"),
            );
        }
        panel = panel.child(list);

        if !self.characters.is_empty() {
            panel = panel.child(div().text_sm().text_color(rgb(muted)).child("已有角色"));
            let mut existing = div().flex().flex_col().gap_1();
            for character in self.characters.clone() {
                let delete_character = character.clone();
                let display = label_for(&character.name, &self.labels);
                existing = existing.child(
                    div()
                        .flex()
                        .justify_between()
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .border_1()
                        .border_color(rgb(border))
                        .text_sm()
                        .text_color(rgb(text))
                        .items_center()
                        .gap_2()
                        .child(self.character_avatar(&character.name, &display, false))
                        .child(div().flex_1().min_w(px(0.)).child(display))
                        .child(
                            div()
                                .id(SharedString::from(format!(
                                    "delete-char-{}",
                                    character.name
                                )))
                                .px_1()
                                .text_xs()
                                .text_color(rgb(muted))
                                .cursor_pointer()
                                .on_click(cx.listener(move |view, _, _window, cx| {
                                    cx.stop_propagation();
                                    view.request_delete_character(delete_character.clone(), cx);
                                }))
                                .child("删除"),
                        ),
                );
            }
            panel = panel.child(existing);
        }

        panel = panel.child(
            div()
                .flex()
                .gap_2()
                .items_center()
                .child(
                    div().flex_1().child(
                        Input::new(&self.character_name_input)
                            .text_color(rgb(text))
                            .bg(rgb(self.bg())),
                    ),
                )
                .child(
                    div()
                        .id("create-character")
                        .px_3()
                        .py_1()
                        .rounded_md()
                        .bg(rgb(app::ACCENT_COLOR))
                        .text_color(rgb(0xffffff))
                        .text_sm()
                        .cursor_pointer()
                        .on_click(cx.listener(|view, _, _window, cx| {
                            view.create_named_character(cx);
                        }))
                        .child("创建"),
                ),
        );
        panel = panel.child(div().flex().justify_end().child(self.top_button(
            SharedString::from("关闭"),
            SharedString::from("pending-close"),
            cx,
            |view, _window, cx| {
                view.close_pending(cx);
            },
        )));

        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .occlude()
            .bg(rgba(0x050609aa))
            .child(enter(panel, "pending-enter", 200, 8.0))
    }

    fn render_confirm(&self, action: &ConfirmAction, cx: &mut Context<Self>) -> gpui_kit::Div {
        let text = self.text();
        let border = self.border();
        let surface = self.surface();
        let message = match action {
            ConfirmAction::DeleteMod(item) => format!(
                "删除 mod「{}」？{}文件夹将移入库内 _trash 备份目录。",
                item.name,
                if item.enabled {
                    "当前已开启，会先关闭并移出命名空间；"
                } else {
                    ""
                }
            ),
            ConfirmAction::DeleteCharacter(character) => format!(
                "删除角色 {}？将移除 {}（不动 mod）。",
                character.name, character.file_name
            ),
        };
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .occlude()
            .bg(rgba(0x050609aa))
            .child(enter(
                div()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .w(px(420.0))
                    .p_5()
                    .rounded(px(16.0))
                    .border_1()
                    .border_color(rgb(border))
                    .bg(rgb(surface))
                    .child(div().text_sm().text_color(rgb(text)).child(message))
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap_2()
                            .child(self.top_button(
                                SharedString::from("取消"),
                                SharedString::from("confirm-cancel"),
                                cx,
                                |view, _window, cx| {
                                    view.cancel_confirm(cx);
                                },
                            ))
                            .child(
                                div()
                                    .id("confirm-ok")
                                    .px_3()
                                    .py_1()
                                    .rounded_md()
                                    .bg(rgb(0xdc2626))
                                    .text_color(rgb(0xffffff))
                                    .text_sm()
                                    .cursor_pointer()
                                    .on_click(
                                        cx.listener(|view, _, _window, cx| view.confirm_action(cx)),
                                    )
                                    .child("确认删除"),
                            ),
                    ),
                "confirm-enter",
                200,
                8.0,
            ))
    }

    fn panel_button(
        &self,
        label: SharedString,
        id: SharedString,
        danger: bool,
        cx: &mut Context<Self>,
        handler: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        let border = self.border();
        let text = self.text();
        let surface = self.surface();
        let hover = self.hover_bg();
        let pressed = self.active_bg();
        div()
            .id(id)
            .flex()
            .flex_1()
            .items_center()
            .justify_center()
            .h(px(38.0))
            .rounded_md()
            .border_1()
            .border_color(rgb(border))
            .bg(rgb(surface))
            .text_xs()
            .text_color(rgb(if danger { 0xdc2626 } else { text }))
            .cursor_pointer()
            .hover(move |style| style.bg(rgb(hover)))
            .active(move |style| style.bg(rgb(pressed)))
            .on_click(cx.listener(move |view, _, window, cx| handler(view, window, cx)))
            .child(label)
    }
}

impl Render for AppView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !cx.has_active_drag() {
            self.file_drag = false;
            self.drag_character = None;
        }
        self.toggle_feedback
            .retain(|_, (_, start)| start.elapsed() < TOGGLE_DURATION);
        if !self.toggle_feedback.is_empty() {
            window.request_animation_frame();
        }
        if self.modal_config && self.config_fields.is_none() {
            self.prepare_config_fields(self.profile.clone(), window, cx);
        }

        let width = f32::from(window.viewport_size().width);
        let height = f32::from(window.viewport_size().height);
        let details = self.details_open && !self.character_page && width >= 1120.;
        let mut available = width;
        let mut body = div().flex().flex_1().min_h_0();
        if !self.sidebar_collapsed {
            available -= SIDEBAR_WIDTH;
            body = body.child(enter(self.render_sidebar(cx), "sidebar", 180, 0.));
        }
        if details {
            available -= DETAIL_WIDTH;
        }
        let mut center = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .child(self.library_header(width, cx));
        center = center.child(self.library(available, !details, cx));
        body = body.child(center);
        if details {
            let selected = {
                let visible = self.visible_mods();
                visible
                    .iter()
                    .copied()
                    .find(|m| Some(&m.id) == self.inspected_id.as_ref())
                    .or_else(|| visible.first().copied())
                    .cloned()
            };
            if let Some(item) = &selected
                && item.has_cover
            {
                self.load_cover(item.id.clone(), cx);
            }
            body = body.child(self.render_detail(selected, cx));
        }
        let mut root = div()
            .on_drag_move(
                cx.listener(|view, _: &DragMoveEvent<ExternalPaths>, _, cx| {
                    if !view.file_drag {
                        view.file_drag = true;
                        cx.notify();
                    }
                }),
            )
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .rounded_lg()
            .overflow_hidden()
            .bg(rgb(self.bg()))
            .text_color(rgb(self.text()))
            .child(self.render_titlebar(window, cx))
            .child(body)
            .child(self.render_launch_button(cx));

        if let Some(id) = self.selected_mod_id.as_ref()
            && let Some(item) = self.mods.iter().find(|item| &item.id == id)
        {
            root = root.child(self.preview(item, width, height, cx));
        }
        if self.modal_config {
            root = root.child(self.render_config_modal(cx));
        }
        if self.modal_pending {
            root = root.child(self.render_pending_modal(cx));
        }
        if let Some(action) = self.confirm.as_ref() {
            root = root.child(self.render_confirm(action, cx));
        }
        if let Some((message, ok)) = &self.status {
            let toast = div()
                .flex()
                .items_center()
                .gap_3()
                .p_3()
                .max_w(px(720.))
                .rounded_lg()
                .bg(rgb(0x25262c))
                .border_1()
                .border_color(rgb(0x42434b))
                .shadow_lg()
                .child(icon(
                    if *ok { "circle-check" } else { "circle-off" },
                    18.,
                    if *ok { GREEN } else { BLUE },
                ))
                .child(
                    div()
                        .text_sm()
                        .text_color(rgb(0xffffff))
                        .child(message.clone()),
                )
                .child(
                    div()
                        .id("dismiss-toast")
                        .cursor_pointer()
                        .child(icon("x", 16., 0xd4d4d8))
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.status = None;
                            cx.notify();
                        })),
                );
            root = root.child(
                div()
                    .absolute()
                    .bottom(px(LAUNCH_CLEARANCE + 8.0))
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .child(enter(toast, ("toast", self.status_id), 220, 14.)),
            );
        }
        root
    }
}
