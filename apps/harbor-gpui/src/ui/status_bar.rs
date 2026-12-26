use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::switch::Switch;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{Context, IntoElement, ParentElement as _, Styled as _, div, px};

use crate::theme::HarborTheme;
use crate::ui::app_view::HarborApp;

pub fn render_status_bar(app: &HarborApp, cx: &mut Context<HarborApp>) -> impl IntoElement {
    let t = HarborTheme::obsidian();
    let active_ssh_count = app.services.active_server_ids().len();
    let active_cwd = app
        .selected_workspace()
        .and_then(|ws| ws.active_session())
        .and_then(|s| s.cwd.clone().or_else(|| s.emulator.current_cwd()));
    let has_agent = app
        .workspaces
        .values()
        .any(crate::state::ServerWorkspace::has_active_agent);

    let cli_enabled = app.cli_gate.is_enabled();
    let active_clients = app.cli_gate.active_client_count();
    let ipc_online = app.ipc_bound;

    let (ipc_dot, ipc_label) = if !ipc_online {
        (t.warn(), "IPC 未启动".to_owned())
    } else if !cli_enabled {
        (t.danger(), "CLI 已禁用 / 熔断".to_owned())
    } else if has_agent {
        (t.agent(), format!("CLI 控制中 ({active_clients})"))
    } else {
        (t.ok(), format!("CLI 就绪 ({active_clients})"))
    };

    div()
        .w_full()
        .h(px(28.0))
        .px(px(14.0))
        .bg(t.bg_status_bar())
        .border_t_1()
        .border_color(t.border())
        .flex()
        .items_center()
        .justify_between()
        .text_size(px(11.0))
        .text_color(t.text_secondary())
        // Left: SSH keep-alive + CWD
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(div().w(px(6.0)).h(px(6.0)).rounded_full().bg(
                            if active_ssh_count > 0 {
                                t.ok()
                            } else {
                                t.text_muted()
                            },
                        ))
                        .child(format!("保活 SSH: {active_ssh_count}")),
                )
                .when_some(active_cwd, |el, cwd| {
                    el.child(div().w(px(1.0)).h(px(11.0)).bg(t.border_strong()))
                        .child(
                            div()
                                .max_w(px(360.0))
                                .truncate()
                                .text_color(t.cyan())
                                .child(format!("CWD {cwd}")),
                        )
                }),
        )
        // Right: CLI IPC status + toggle switch + kill switch + install CLI
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(div().w(px(6.0)).h(px(6.0)).rounded_full().bg(ipc_dot))
                        .child(ipc_label),
                )
                .child(div().w(px(1.0)).h(px(11.0)).bg(t.border_strong()))
                .child(
                    Switch::new("cli-control-switch")
                        .xsmall()
                        .checked(cli_enabled)
                        .label("允许本地 CLI 控制")
                        .color(t.ok())
                        .on_change(cx.listener(|this, checked: &bool, _window, cx| {
                            this.set_cli_control_enabled(*checked, cx);
                        })),
                )
                .child(
                    Button::new("cli-kill-switch-btn")
                        .danger()
                        .xsmall()
                        .label("一键熔断")
                        .on_click(cx.listener(|this, _, _window, cx| {
                            this.trigger_cli_kill_switch(cx);
                        })),
                )
                .child(
                    Button::new("install-cli-btn")
                        .ghost()
                        .xsmall()
                        .label("安装 CLI")
                        .on_click(cx.listener(|this, _, _window, cx| {
                            this.install_cli(cx);
                        })),
                ),
        )
}
