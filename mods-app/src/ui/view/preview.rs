use super::*;
use gpui_kit::Stateful;

impl AppView {
    pub(super) fn open_preview(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.detail_focus.focus(window, cx);
        self.select_mod(id, cx);
    }

    fn close_preview(&mut self, cx: &mut Context<Self>) {
        self.selected_mod_id = None;
        cx.notify();
    }

    fn step_preview(&mut self, step: isize, cx: &mut Context<Self>) {
        let visible = self.visible_mods();
        if visible.is_empty() {
            return;
        }
        let current = visible
            .iter()
            .position(|item| Some(&item.id) == self.selected_mod_id.as_ref());
        let index = match current {
            Some(i) => (i as isize + step).rem_euclid(visible.len() as isize) as usize,
            None if step < 0 => visible.len() - 1,
            None => 0,
        };
        self.select_mod(visible[index].id.clone(), cx);
    }

    pub(super) fn preview(
        &self,
        item: &ModInfo,
        width: f32,
        height: f32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let busy = self.busy.contains(&item.id);
        let muted = self.muted();
        let toggle = item.clone();
        let cover = item.clone();
        let folder = item.clone();
        let delete = item.clone();
        let mut panel = div()
            .id(format!("preview-info-{}", item.id))
            .rounded_r(px(20.))
            .flex()
            .flex_col()
            .h_full()
            .w(px(350.))
            .flex_shrink_0()
            .overflow_y_scroll()
            .p_6()
            .gap_4()
            .bg(rgb(self.surface()))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .items_center()
                            .text_sm()
                            .child(div().size(px(8.)).rounded_full().bg(rgb(if item.enabled {
                                GREEN
                            } else {
                                muted
                            })))
                            .child(if item.enabled {
                                "已开启"
                            } else {
                                "已关闭"
                            }),
                    )
                    .child(self.tool("close-preview", "x", "", cx, |v, _, cx| v.close_preview(cx))),
            )
            .child(
                div()
                    .text_xl()
                    .font_weight(FontWeight::BOLD)
                    .child(item.name.clone()),
            )
            .child(
                div()
                    .id("preview-toggle")
                    .h(px(44.))
                    .flex_shrink_0()
                    .rounded_lg()
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .bg(rgb(if item.enabled {
                        self.hover_bg()
                    } else {
                        app::ACCENT_COLOR
                    }))
                    .text_color(rgb(if item.enabled { self.text() } else { 0xffffff }))
                    .hover(|s| s.opacity(0.85))
                    .child(icon(
                        "power",
                        17.,
                        if item.enabled { self.text() } else { 0xffffff },
                    ))
                    .child(if busy {
                        "处理中…"
                    } else if item.enabled {
                        "关闭模组"
                    } else {
                        "开启模组"
                    })
                    .on_click(cx.listener(move |v, _, _, cx| v.toggle_mod(toggle.clone(), cx))),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .flex_shrink_0()
                    .child(self.panel_button(
                        "粘贴封面".into(),
                        "paste".into(),
                        false,
                        cx,
                        move |v, _, cx| v.import_cover(cover.clone(), cx),
                    ))
                    .child(self.panel_button(
                        "打开目录".into(),
                        "folder".into(),
                        false,
                        cx,
                        move |v, _, cx| v.open_folder(folder.clone(), cx),
                    )),
            );
        for (label, value) in [
            ("角色", label_for(&item.character, &self.labels)),
            (
                "换装编号",
                item.swapvar_id
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| "—".into()),
            ),
            (
                "来源",
                item.host_url
                    .as_deref()
                    .map(app::source_label)
                    .unwrap_or_else(|| "本地导入".into()),
            ),
            ("库内标识", item.id.clone()),
            ("源目录", item.source.clone()),
        ] {
            panel = panel.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .flex_shrink_0()
                    .child(div().text_xs().text_color(rgb(muted)).child(label))
                    .child(div().text_sm().child(value)),
            );
        }
        panel = panel.child(div().flex().flex_shrink_0().child(self.panel_button(
            "删除模组".into(),
            "delete".into(),
            true,
            cx,
            move |v, _, cx| v.request_delete_mod(delete.clone(), cx),
        )));
        let photo = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .relative()
            .overflow_hidden()
            .rounded_l(px(20.))
            .bg(rgb(0x0b0c0e))
            .child(self.cover(item, super::gallery::CoverStyle::Preview))
            .child(
                div()
                    .absolute()
                    .bottom_4()
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .p_1()
                            .rounded_full()
                            .bg(rgba(0x111218dd))
                            .child(self.preview_arrow(-1, cx))
                            .child(self.preview_arrow(1, cx)),
                    ),
            );
        let dialog = div()
            .id("preview-window")
            .occlude()
            .flex()
            .rounded(px(20.))
            .overflow_hidden()
            .w(px((width - 100.).min(1210.)))
            .h(px((height - 96.).min(800.)))
            .shadow_lg()
            .child(photo)
            .child(enter(panel, format!("preview-panel-{}", item.id), 190, 8.));
        div()
            .id("preview")
            .track_focus(&self.detail_focus)
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .on_key_down(cx.listener(|v, event: &gpui_kit::KeyDownEvent, _, cx| {
                if v.confirm.is_some() {
                    return;
                }
                match event.keystroke.key.as_str() {
                    "escape" => v.close_preview(cx),
                    "left" => v.step_preview(-1, cx),
                    "right" => v.step_preview(1, cx),
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .child(
                div()
                    .id("preview-backdrop")
                    .absolute()
                    .inset_0()
                    .bg(rgba(0x030408d6))
                    .on_click(cx.listener(|v, _, _, cx| v.close_preview(cx))),
            )
            .child(enter(dialog, "preview-enter", 240, 22.))
    }

    fn preview_arrow(&self, step: isize, cx: &mut Context<Self>) -> Stateful<Div> {
        let glyph = if step < 0 {
            "chevron-left"
        } else {
            "chevron-right"
        };
        div()
            .id(glyph)
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .size(px(38.))
            .cursor_pointer()
            .hover(|s| s.bg(rgba(0xffffff30)))
            .child(icon(glyph, 20., 0xffffff))
            .on_click(cx.listener(move |v, _, _, cx| v.step_preview(step, cx)))
    }
}
