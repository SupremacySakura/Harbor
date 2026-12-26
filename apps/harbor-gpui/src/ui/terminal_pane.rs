use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, div, px, rgb, rgba,
};
use opspilot_domain::Id;

use crate::state::{ConnectionStatus, MAX_SESSIONS_PER_SERVER, ServerWorkspace};
use crate::theme::HarborTheme;
use crate::ui::app_view::HarborApp;

pub fn render_terminal_pane(
    server_id: Id,
    workspace: &ServerWorkspace,
    cx: &mut Context<HarborApp>,
) -> impl IntoElement {
    let t = HarborTheme::obsidian();
    let is_connected = matches!(workspace.status, ConnectionStatus::Ready);
    let active_count = workspace.sessions.iter().filter(|s| !s.closed).count();
    let active_session = workspace.active_session();
    let active_is_agent =
        active_session.is_some_and(|s| s.is_agent && !s.closed && !s.human_took_over);
    let active_agent_taken_over =
        active_session.is_some_and(|s| s.is_agent && !s.closed && s.human_took_over);

    let mut tabs = div()
        .flex()
        .items_center()
        .gap(px(4.0))
        .min_w_0()
        .overflow_x_hidden();

    for (idx, session) in workspace.sessions.iter().enumerate() {
        let is_active = workspace.active_session_id == Some(session.session_id);
        let is_agent_live = session.is_agent && !session.closed && !session.human_took_over;
        let sid = session.session_id;
        let display_title = if session.title.is_empty() {
            format!("shell #{}", idx + 1)
        } else {
            session.title.clone()
        };

        tabs = tabs.child(
            div()
                .id(gpui_kit::SharedString::from(format!("term-tab-{sid}")))
                .h(px(24.0))
                .px(px(8.0))
                .rounded(px(4.0))
                .border_1()
                .border_color(if is_agent_live && is_active {
                    rgba(0xA78B_FA73).into()
                } else if is_active {
                    t.border_strong()
                } else {
                    rgba(0x0000_0000).into()
                })
                .bg(if is_agent_live && is_active {
                    t.agent_soft()
                } else if is_active {
                    rgba(0xFFFF_FF14).into()
                } else {
                    rgba(0x0000_0000).into()
                })
                .hover(|s| if is_active { s } else { s.bg(t.bg_hover()) })
                .cursor_pointer()
                .flex()
                .items_center()
                .gap(px(6.0))
                .text_size(px(11.5))
                .text_color(if is_agent_live && is_active {
                    rgb(0xDDD6FE).into()
                } else if is_active {
                    rgb(0xFFFFFF).into()
                } else if session.closed {
                    rgba(0x6E76_8A99).into()
                } else {
                    t.text_secondary()
                })
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.focus_terminal_session(server_id, sid, window, cx);
                }))
                .child(if is_agent_live {
                    div()
                        .w(px(6.0))
                        .h(px(6.0))
                        .rounded_full()
                        .bg(t.agent())
                        .into_any_element()
                } else {
                    div()
                        .text_size(px(10.0))
                        .text_color(if session.closed { t.danger() } else { t.cyan() })
                        .child(">_")
                        .into_any_element()
                })
                .child(div().max_w(px(150.0)).truncate().child(display_title))
                .when(session.human_took_over && session.is_agent, |el| {
                    el.child(
                        div()
                            .text_size(px(9.5))
                            .text_color(t.warn())
                            .child("已接管"),
                    )
                })
                .child(
                    div()
                        .id(gpui_kit::SharedString::from(format!("term-close-{sid}")))
                        .px(px(2.0))
                        .rounded(px(3.0))
                        .hover(|s| s.bg(rgba(0xFFFF_FF1F)).text_color(rgb(0xFFFFFF)))
                        .text_size(px(11.0))
                        .text_color(t.text_muted())
                        .on_click(cx.listener(move |this, _, _window, cx| {
                            cx.stop_propagation();
                            this.close_terminal_session(server_id, sid, cx);
                        }))
                        .child("×"),
                ),
        );
    }

    if is_connected && active_count < MAX_SESSIONS_PER_SERVER {
        tabs = tabs.child(
            Button::new("new-term-session-btn")
                .ghost()
                .xsmall()
                .tooltip("新建终端会话")
                .label("+")
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.open_terminal_session(server_id, None, false, None, window, cx);
                })),
        );
    }

    let body = if let Some(session) = active_session {
        div()
            .flex_1()
            .min_h_0()
            .w_full()
            .bg(t.bg_term())
            .child(session.view.clone())
            .into_any_element()
    } else if is_connected {
        div()
            .flex_1()
            .bg(t.bg_term())
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(10.0))
            .child(
                div()
                    .text_size(px(13.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.text_primary())
                    .child("SSH 已连接，尚未打开终端"),
            )
            .child(
                Button::new("open-first-terminal-btn")
                    .primary()
                    .small()
                    .label("打开 Shell 终端")
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_terminal_session(server_id, None, false, None, window, cx);
                    })),
            )
            .into_any_element()
    } else {
        div()
            .flex_1()
            .bg(t.bg_term())
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(10.0))
            .child(
                div()
                    .text_size(px(13.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.text_primary())
                    .child("服务器未连接"),
            )
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(t.text_muted())
                    .child("点击连接建立保活 SSH 会话，支持最多 8 个并发终端与 AI Agent 协同接管"),
            )
            .child(
                Button::new("connect-from-term-empty")
                    .primary()
                    .small()
                    .label("连接服务器")
                    .on_click(cx.listener(move |this, _, _window, cx| {
                        this.connect_server(server_id, cx);
                    })),
            )
            .into_any_element()
    };

    div()
        .size_full()
        .min_h_0()
        .bg(t.bg_term())
        .flex()
        .flex_col()
        // Terminal tabbar
        .child(
            div()
                .h(px(34.0))
                .px(px(8.0))
                .bg(t.bg_term_bar())
                .border_b_1()
                .border_color(t.border())
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(tabs)
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .when(active_is_agent, |el| {
                            let sid = active_session.map(|s| s.session_id);
                            el.child(
                                Button::new("agent-takeover-ctrlc-btn")
                                    .danger()
                                    .xsmall()
                                    .label("Ctrl+C 接管中断")
                                    .on_click(cx.listener(move |this, _, _window, cx| {
                                        if let Some(session_id) = sid {
                                            this.take_over_and_interrupt(server_id, session_id, cx);
                                        }
                                    })),
                            )
                        })
                        .when(active_agent_taken_over, |el| {
                            let sid = active_session.map(|s| s.session_id);
                            el.child(
                                Button::new("agent-hand-back-btn")
                                    .primary()
                                    .xsmall()
                                    .label("交还 Agent")
                                    .on_click(cx.listener(move |this, _, _window, cx| {
                                        if let Some(session_id) = sid {
                                            this.hand_back_to_agent(server_id, session_id, cx);
                                        }
                                    })),
                            )
                        })
                        .when_some(active_session.map(|s| s.session_id), |el, sid| {
                            el.child(
                                Button::new("open-history-btn")
                                    .ghost()
                                    .xsmall()
                                    .tooltip("搜索命令历史 (Ctrl+R)")
                                    .label("历史 ⌃R")
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.open_command_history(server_id, sid, window, cx);
                                    })),
                            )
                        }),
                ),
        )
        .child(body)
}
