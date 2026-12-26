use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, div, px, rgb, rgba,
};
use opspilot_domain::Id;

use crate::state::{ServerWorkspace, SplitSecondaryView, WorkspaceTab};
use crate::theme::HarborTheme;
use crate::ui::app_view::HarborApp;

pub fn render_tabs_bar(
    server_id: Id,
    workspace: &ServerWorkspace,
    cx: &mut Context<HarborApp>,
) -> impl IntoElement {
    let t = HarborTheme::obsidian();
    let session_count = workspace.sessions.iter().filter(|s| !s.closed).count();
    let container_count = workspace.docker_containers.len();

    let tabs: Vec<(WorkspaceTab, &'static str, Option<String>)> = vec![
        (
            WorkspaceTab::Terminal,
            "终端",
            (session_count > 0).then(|| format!("{session_count}")),
        ),
        (WorkspaceTab::Files, "SFTP 文件", None),
        (WorkspaceTab::Monitor, "系统监控", None),
        (
            WorkspaceTab::Docker,
            "Docker",
            (container_count > 0).then(|| format!("{container_count}")),
        ),
    ];

    let mut left = div().flex().items_center().gap(px(4.0));
    for (idx, (tab, label, count)) in tabs.into_iter().enumerate() {
        let active = workspace.active_tab == tab;
        left = left.child(
            div()
                .id(("ws-tab", idx))
                .h(px(26.0))
                .px(px(10.0))
                .rounded(px(5.0))
                .border_1()
                .border_color(if active {
                    t.border_strong()
                } else {
                    rgba(0x0000_0000).into()
                })
                .when(active, |el| el.bg(t.bg_elevated()))
                .hover(|s| if active { s } else { s.bg(t.bg_hover()) })
                .cursor_pointer()
                .flex()
                .items_center()
                .gap(px(6.0))
                .text_size(px(12.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(if active {
                    rgb(0xFFFFFF).into()
                } else {
                    t.text_secondary()
                })
                .on_click(cx.listener(move |this, _, _window, cx| {
                    this.set_active_tab(server_id, tab, cx);
                }))
                .child(label)
                .when_some(count, |el, badge| {
                    el.child(
                        div()
                            .text_size(px(10.0))
                            .text_color(t.text_muted())
                            .child(badge),
                    )
                }),
        );
    }

    let mut right = div().flex().items_center().gap(px(4.0));
    if workspace.split_open {
        right = right.child(
            div()
                .mr(px(4.0))
                .text_size(px(11.0))
                .text_color(t.text_muted())
                .child("右侧分屏:"),
        );
        for (idx, view) in [
            SplitSecondaryView::Files,
            SplitSecondaryView::Monitor,
            SplitSecondaryView::Docker,
        ]
        .into_iter()
        .enumerate()
        {
            let active = workspace.split_view == view;
            right = right.child(
                div()
                    .id(("split-chip", idx))
                    .px(px(8.0))
                    .py(px(2.0))
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(if active {
                        rgba(0x7C87_F266).into()
                    } else {
                        t.border()
                    })
                    .when(active, |el| el.bg(t.accent_soft()))
                    .hover(|s| if active { s } else { s.bg(t.bg_hover()) })
                    .cursor_pointer()
                    .text_size(px(11.0))
                    .font_weight(if active {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::NORMAL
                    })
                    .text_color(if active {
                        t.accent_bright()
                    } else {
                        t.text_secondary()
                    })
                    .on_click(cx.listener(move |this, _, _window, cx| {
                        this.set_split_view(server_id, view, cx);
                    }))
                    .child(view.label()),
            );
        }
    }

    div()
        .w_full()
        .h(px(38.0))
        .px(px(16.0))
        .bg(t.bg_app())
        .border_b_1()
        .border_color(t.border())
        .flex()
        .items_center()
        .justify_between()
        .child(left)
        .child(right)
}
