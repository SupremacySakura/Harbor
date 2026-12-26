use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{Context, FontWeight, IntoElement, ParentElement as _, Styled as _, div, px, rgba};
use opspilot_domain::Server;

use crate::state::{ConnectionStatus, ServerWorkspace};
use crate::theme::HarborTheme;
use crate::ui::app_view::HarborApp;

pub fn render_topbar(
    server: &Server,
    workspace: &ServerWorkspace,
    cx: &mut Context<HarborApp>,
) -> impl IntoElement {
    let t = HarborTheme::obsidian();
    let (status_label, status_fg, status_bg) = match &workspace.status {
        ConnectionStatus::Ready => ("已连接", t.ok(), t.ok_soft()),
        ConnectionStatus::Connecting => ("连接中…", t.warn(), t.warn_soft()),
        ConnectionStatus::Error(_) => ("连接异常", t.danger(), t.danger_soft()),
        ConnectionStatus::Disconnected => ("未连接", t.text_muted(), t.bg_hover()),
    };

    let has_agent = workspace.has_active_agent();
    let latest = workspace.latest_monitor();
    let cpu_pct = latest.and_then(|m| m.cpu_percent);
    let mem_pct = latest.and_then(|m| {
        m.memory.as_ref().and_then(|mem| {
            (mem.total_bytes > 0)
                .then_some((mem.used_bytes as f64 / mem.total_bytes as f64) * 100.0)
        })
    });
    let disk_pct = latest.and_then(|m| {
        m.disk.as_ref().and_then(|d| {
            (d.total_bytes > 0).then_some((d.used_bytes as f64 / d.total_bytes as f64) * 100.0)
        })
    });

    let server_id = server.id;
    let is_connected = matches!(workspace.status, ConnectionStatus::Ready);
    let is_connecting = matches!(workspace.status, ConnectionStatus::Connecting);

    div()
        .w_full()
        .px(px(16.0))
        .py(px(10.0))
        .bg(t.bg_subtle())
        .border_b_1()
        .border_color(t.border())
        .flex()
        .items_center()
        .gap(px(16.0))
        // Title & endpoint
        .child(
            div()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_size(px(15.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(t.text_primary())
                                .child(server.name.clone()),
                        )
                        // Status pill
                        .child(
                            div()
                                .px(px(7.0))
                                .py(px(2.0))
                                .rounded(px(4.0))
                                .bg(status_bg)
                                .flex()
                                .items_center()
                                .gap(px(5.0))
                                .text_size(px(10.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(status_fg)
                                .child(div().w(px(5.0)).h(px(5.0)).rounded_full().bg(status_fg))
                                .child(status_label),
                        )
                        // Live Agent activity badge
                        .when(has_agent, |el| {
                            el.child(
                                div()
                                    .px(px(8.0))
                                    .py(px(2.0))
                                    .rounded(px(4.0))
                                    .bg(t.agent_soft())
                                    .border_1()
                                    .border_color(rgba(0xA78B_FA59))
                                    .flex()
                                    .items_center()
                                    .gap(px(5.0))
                                    .text_size(px(10.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(t.agent())
                                    .child(div().w(px(5.0)).h(px(5.0)).rounded_full().bg(t.agent()))
                                    .child("AI Agent 正在操作终端"),
                            )
                        }),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(t.text_muted())
                        .child(format!("{}@{}:{}", server.user, server.host, server.port)),
                ),
        )
        // Mini CPU/MEM/DISK bars
        .child(
            div()
                .ml_auto()
                .flex()
                .items_center()
                .gap(px(14.0))
                .child(mini_metric("CPU", cpu_pct, t))
                .child(mini_metric("MEM", mem_pct, t))
                .child(mini_metric("DISK", disk_pct, t)),
        )
        // Actions
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(
                    Button::new("toggle-split-btn")
                        .secondary()
                        .small()
                        .toggled(workspace.split_open)
                        .label("◧ 分屏")
                        .on_click(cx.listener(move |this, _, _window, cx| {
                            this.toggle_split(server_id, cx);
                        })),
                )
                .child(
                    Button::new("edit-server-btn")
                        .ghost()
                        .small()
                        .label("编辑")
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.open_server_form(Some(server_id), window, cx);
                        })),
                )
                .child(
                    Button::new("delete-server-btn")
                        .ghost()
                        .small()
                        .label("删除")
                        .on_click(cx.listener(move |this, _, _window, cx| {
                            this.prompt_delete_server(server_id, cx);
                        })),
                )
                .child(if is_connected {
                    Button::new("disconnect-server-btn")
                        .danger()
                        .small()
                        .label("断开")
                        .on_click(cx.listener(move |this, _, _window, cx| {
                            this.disconnect_server(server_id, cx);
                        }))
                } else {
                    Button::new("connect-server-btn")
                        .primary()
                        .small()
                        .loading(is_connecting)
                        .label(if is_connecting {
                            "连接中…"
                        } else {
                            "连接"
                        })
                        .on_click(cx.listener(move |this, _, _window, cx| {
                            this.connect_server(server_id, cx);
                        }))
                }),
        )
}

fn mini_metric(label: &str, value: Option<f64>, t: HarborTheme) -> impl IntoElement {
    let pct = value.unwrap_or(0.0).clamp(0.0, 100.0);
    let text = match value {
        Some(v) => format!("{v:.0}%"),
        None => "--".to_owned(),
    };
    let bar_color = if pct >= 90.0 {
        t.danger()
    } else if pct >= 75.0 {
        t.warn()
    } else {
        t.cyan()
    };

    div()
        .w(px(82.0))
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .text_size(px(10.5))
                .child(div().text_color(t.text_muted()).child(label.to_owned()))
                .child(
                    div()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(t.text_primary())
                        .child(text),
                ),
        )
        .child(
            div()
                .w_full()
                .h(px(4.0))
                .rounded(px(2.0))
                .bg(rgba(0xFFFF_FF14))
                .overflow_hidden()
                .child(
                    div()
                        .h_full()
                        .w(gpui_kit::relative((pct / 100.0) as f32))
                        .bg(bar_color),
                ),
        )
}
