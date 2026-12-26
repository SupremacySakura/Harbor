use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::{
    Context, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, div, px, rgba,
};
use opspilot_domain::Id;
use opspilot_remote_adapters::DockerAction;

use crate::state::{ConnectionStatus, ServerWorkspace};
use crate::theme::HarborTheme;
use crate::ui::app_view::HarborApp;

pub fn render_docker_pane(
    server_id: Id,
    workspace: &ServerWorkspace,
    cx: &mut Context<HarborApp>,
) -> impl IntoElement {
    let t = HarborTheme::obsidian();
    let is_connected = matches!(workspace.status, ConnectionStatus::Ready);

    let toolbar = div()
        .h(px(34.0))
        .px(px(12.0))
        .bg(t.bg_subtle())
        .border_b_1()
        .border_color(t.border())
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .text_size(px(12.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(t.text_primary())
                        .child("Docker 容器"),
                )
                .child(
                    div()
                        .text_size(px(10.5))
                        .text_color(t.text_muted())
                        .child(format!("{} 个", workspace.docker_containers.len())),
                ),
        )
        .child(
            Button::new("docker-refresh-btn")
                .secondary()
                .xsmall()
                .loading(workspace.docker_loading)
                .label("刷新")
                .on_click(cx.listener(move |this, _, _window, cx| {
                    this.load_docker_containers(server_id, cx);
                })),
        );

    if let Some((container_name, logs)) = &workspace.docker_logs {
        return div()
            .size_full()
            .min_h_0()
            .bg(t.bg_app())
            .flex()
            .flex_col()
            .child(
                div()
                    .h(px(34.0))
                    .px(px(12.0))
                    .bg(t.bg_subtle())
                    .border_b_1()
                    .border_color(t.border())
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.text_primary())
                            .child(format!("容器日志 · {container_name}")),
                    )
                    .child(
                        Button::new("docker-close-logs-btn")
                            .ghost()
                            .xsmall()
                            .label("返回容器列表")
                            .on_click(cx.listener(move |this, _, _window, cx| {
                                this.close_docker_logs(server_id, cx);
                            })),
                    ),
            )
            .child(
                div()
                    .id("docker-logs-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .bg(t.bg_term())
                    .p(px(12.0))
                    .text_size(px(11.5))
                    .text_color(t.text_primary())
                    .child(if logs.is_empty() {
                        "（无日志输出）".to_owned()
                    } else {
                        logs.clone()
                    }),
            )
            .into_any_element();
    }

    let body = if !is_connected {
        div()
            .flex_1()
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(12.0))
            .text_color(t.text_muted())
            .child("连接服务器后查看和管理 Docker 容器")
            .into_any_element()
    } else if let Some(err) = &workspace.docker_error {
        div()
            .flex_1()
            .p(px(16.0))
            .text_size(px(12.0))
            .text_color(t.danger())
            .child(format!("加载容器失败：{err}"))
            .into_any_element()
    } else if workspace.docker_containers.is_empty() {
        div()
            .flex_1()
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(12.0))
            .text_color(t.text_muted())
            .child(if workspace.docker_loading {
                "正在获取容器列表…"
            } else {
                "暂无 Docker 容器"
            })
            .into_any_element()
    } else {
        let mut table = div()
            .id("docker-container-list")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .child(
                div()
                    .px(px(12.0))
                    .py(px(6.0))
                    .border_b_1()
                    .border_color(t.border())
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .text_size(px(10.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.text_muted())
                    .child(div().w(px(130.0)).child("容器"))
                    .child(div().w(px(88.0)).child("状态"))
                    .child(div().flex_1().child("镜像 / 端口"))
                    .child(div().w(px(210.0)).flex().justify_end().child("操作")),
            );

        for (idx, c) in workspace.docker_containers.iter().enumerate() {
            let name = c
                .names
                .first()
                .map(|n| n.trim_start_matches('/').to_owned())
                .unwrap_or_else(|| c.id.chars().take(12).collect());
            let is_running = c.state.eq_ignore_ascii_case("running");
            let cid = c.id.clone();
            let cid_logs = cid.clone();
            let cid_exec = cid.clone();
            let cid_start = cid.clone();
            let cid_restart = cid.clone();
            let name_logs = name.clone();
            let name_exec = name.clone();
            let ports_text = if c.ports.is_empty() {
                String::new()
            } else {
                format!(" · {}", c.ports.join(", "))
            };

            table = table.child(
                div()
                    .id(("docker-row", idx))
                    .px(px(12.0))
                    .py(px(7.0))
                    .border_b_1()
                    .border_color(rgba(0xFFFF_FF0B))
                    .hover(|s| s.bg(t.bg_hover()))
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .text_size(px(12.0))
                    .child(
                        div()
                            .w(px(130.0))
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.text_primary())
                            .child(name),
                    )
                    .child(
                        div()
                            .w(px(88.0))
                            .flex()
                            .items_center()
                            .gap(px(5.0))
                            .text_size(px(11.0))
                            .text_color(if is_running { t.ok() } else { t.warn() })
                            .child(
                                div()
                                    .w(px(6.0))
                                    .h(px(6.0))
                                    .rounded_full()
                                    .bg(if is_running { t.ok() } else { t.warn() }),
                            )
                            .child(c.state.clone()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(11.0))
                            .text_color(t.text_secondary())
                            .child(format!("{}{ports_text}", c.image)),
                    )
                    .child(
                        div()
                            .w(px(210.0))
                            .flex()
                            .items_center()
                            .justify_end()
                            .gap(px(3.0))
                            .child(
                                Button::new(("dk-toggle", idx))
                                    .ghost()
                                    .xsmall()
                                    .label(if is_running { "停止" } else { "启动" })
                                    .on_click(cx.listener(move |this, _, _window, cx| {
                                        let action = if is_running {
                                            DockerAction::Stop
                                        } else {
                                            DockerAction::Start
                                        };
                                        this.run_docker_action(
                                            server_id,
                                            cid_start.clone(),
                                            action,
                                            cx,
                                        );
                                    })),
                            )
                            .child(
                                Button::new(("dk-restart", idx))
                                    .ghost()
                                    .xsmall()
                                    .label("重启")
                                    .on_click(cx.listener(move |this, _, _window, cx| {
                                        this.run_docker_action(
                                            server_id,
                                            cid_restart.clone(),
                                            DockerAction::Restart,
                                            cx,
                                        );
                                    })),
                            )
                            .child(
                                Button::new(("dk-logs", idx))
                                    .ghost()
                                    .xsmall()
                                    .label("日志")
                                    .on_click(cx.listener(move |this, _, _window, cx| {
                                        this.load_docker_logs(
                                            server_id,
                                            cid_logs.clone(),
                                            name_logs.clone(),
                                            cx,
                                        );
                                    })),
                            )
                            .child(
                                Button::new(("dk-exec", idx))
                                    .secondary()
                                    .xsmall()
                                    .label("Exec")
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.open_docker_exec(
                                            server_id,
                                            cid_exec.clone(),
                                            name_exec.clone(),
                                            window,
                                            cx,
                                        );
                                    })),
                            ),
                    ),
            );
        }

        table.into_any_element()
    };

    div()
        .size_full()
        .min_h_0()
        .bg(t.bg_app())
        .flex()
        .flex_col()
        .child(toolbar)
        .child(body)
        .into_any_element()
}
