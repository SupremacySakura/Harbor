use std::collections::HashMap;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::{Disableable as _, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, div, px, rgb, rgba,
};
use opspilot_domain::{Id, Server, ServerGroup};

use crate::state::{ConnectionStatus, ServerWorkspace};
use crate::theme::HarborTheme;
use crate::ui::app_view::HarborApp;

pub fn render_sidebar(app: &HarborApp, cx: &mut Context<HarborApp>) -> impl IntoElement {
    let t = HarborTheme::obsidian();
    let query = app
        .search_input
        .read(cx)
        .value()
        .trim()
        .to_ascii_lowercase();
    let filtered: Vec<&Server> = app
        .servers
        .iter()
        .filter(|srv| {
            if query.is_empty() {
                return true;
            }
            srv.name.to_ascii_lowercase().contains(&query)
                || srv.host.to_ascii_lowercase().contains(&query)
                || srv.user.to_ascii_lowercase().contains(&query)
        })
        .collect();

    let favorites: Vec<&Server> = filtered.iter().copied().filter(|s| s.favorite).collect();
    let non_favorites: Vec<&Server> = filtered.iter().copied().filter(|s| !s.favorite).collect();

    let mut list_content = div()
        .id("sidebar-server-list")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .px(px(8.0))
        .pb(px(10.0))
        .flex()
        .flex_col()
        .gap(px(2.0));

    if filtered.is_empty() {
        list_content = list_content.child(
            div()
                .px(px(10.0))
                .py(px(24.0))
                .text_size(px(11.5))
                .text_color(t.text_muted())
                .child(if app.servers.is_empty() {
                    "暂无服务器，点击下方添加或导入 SSH"
                } else {
                    "没有匹配的服务器"
                }),
        );
    } else {
        if !favorites.is_empty() {
            list_content = list_content.child(group_header("收藏", favorites.len(), t));
            for srv in favorites {
                list_content = list_content.child(render_server_row(
                    srv,
                    app.selected_server_id == Some(srv.id),
                    app.workspaces.get(&srv.id),
                    t,
                    cx,
                ));
            }
        }

        // Single-level groups sorted by sort_order.
        let mut sorted_groups: Vec<&ServerGroup> = app.groups.iter().collect();
        sorted_groups.sort_by_key(|g| (g.sort_order, g.name.as_str()));

        let mut grouped_ids: HashMap<Id, Vec<&Server>> = HashMap::new();
        let mut ungrouped: Vec<&Server> = Vec::new();
        for srv in non_favorites {
            if let Some(gid) = srv.group_id
                && sorted_groups.iter().any(|g| g.id == gid)
            {
                grouped_ids.entry(gid).or_default().push(srv);
            } else {
                ungrouped.push(srv);
            }
        }

        for grp in sorted_groups {
            if let Some(items) = grouped_ids.get(&grp.id)
                && !items.is_empty()
            {
                list_content = list_content.child(group_header(&grp.name, items.len(), t));
                for srv in items {
                    list_content = list_content.child(render_server_row(
                        srv,
                        app.selected_server_id == Some(srv.id),
                        app.workspaces.get(&srv.id),
                        t,
                        cx,
                    ));
                }
            }
        }

        if !ungrouped.is_empty() {
            list_content = list_content.child(group_header("未分组", ungrouped.len(), t));
            for srv in ungrouped {
                list_content = list_content.child(render_server_row(
                    srv,
                    app.selected_server_id == Some(srv.id),
                    app.workspaces.get(&srv.id),
                    t,
                    cx,
                ));
            }
        }
    }

    div()
        .w(px(248.0))
        .flex_none()
        .h_full()
        .bg(t.bg_sidebar())
        .border_r_1()
        .border_color(t.border())
        .flex()
        .flex_col()
        // Brand lockup header
        .child(
            div()
                .px(px(12.0))
                .pt(px(12.0))
                .pb(px(8.0))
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
                                .w(px(20.0))
                                .h(px(20.0))
                                .rounded(px(4.0))
                                .bg(t.accent())
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(11.0))
                                .font_weight(gpui_kit::FontWeight::BOLD)
                                .text_color(rgb(0xFFFFFF))
                                .child("H"),
                        )
                        .child(
                            div()
                                .text_size(px(13.0))
                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                .text_color(t.text_primary())
                                .child("Harbor"),
                        )
                        .child(
                            div()
                                .px(px(5.0))
                                .py(px(1.0))
                                .rounded(px(3.0))
                                .bg(t.cyan_soft())
                                .text_size(px(9.5))
                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                .text_color(t.cyan())
                                .child("GPUI"),
                        ),
                )
                .child(
                    Button::new("open-cmd-palette-sidebar")
                        .ghost()
                        .xsmall()
                        .label("⌘K")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_command_palette(window, cx);
                        })),
                ),
        )
        // Search box
        .child(
            div().px(px(10.0)).pb(px(8.0)).child(
                div()
                    .h(px(30.0))
                    .bg(t.bg_app())
                    .border_1()
                    .border_color(t.border())
                    .rounded(px(5.0))
                    .px(px(6.0))
                    .flex()
                    .items_center()
                    .child(
                        Input::new(&app.search_input)
                            .appearance(false)
                            .bordered(false)
                            .cleanable(true),
                    ),
            ),
        )
        // Server list
        .child(list_content)
        // Footer buttons
        .child(
            div()
                .p(px(10.0))
                .border_t_1()
                .border_color(t.border())
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(
                    div().flex_1().child(
                        Button::new("add-server-btn")
                            .primary()
                            .small()
                            .w_full()
                            .label("+ 添加服务器")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_server_form(None, window, cx);
                            })),
                    ),
                )
                .child(
                    Button::new("import-ssh-btn")
                        .secondary()
                        .small()
                        .disabled(app.servers_loading)
                        .label("导入 SSH")
                        .on_click(cx.listener(|this, _, _window, cx| {
                            this.open_ssh_import_modal(cx);
                        })),
                ),
        )
}

fn group_header(label: &str, count: usize, t: HarborTheme) -> impl IntoElement {
    div()
        .px(px(6.0))
        .pt(px(10.0))
        .pb(px(4.0))
        .flex()
        .items_center()
        .justify_between()
        .text_size(px(10.5))
        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
        .text_color(t.text_muted())
        .child(label.to_owned())
        .child(format!("{count}"))
}

fn render_server_row(
    server: &Server,
    is_active: bool,
    workspace: Option<&ServerWorkspace>,
    t: HarborTheme,
    cx: &mut Context<HarborApp>,
) -> impl IntoElement {
    let status = workspace
        .map(|ws| &ws.status)
        .unwrap_or(&ConnectionStatus::Disconnected);
    let dot_color = match status {
        ConnectionStatus::Ready => t.ok(),
        ConnectionStatus::Connecting => t.warn(),
        ConnectionStatus::Error(_) => t.danger(),
        ConnectionStatus::Disconnected => rgba(0x6A72_8566).into(),
    };
    let has_agent = workspace.is_some_and(ServerWorkspace::has_active_agent);
    let cpu_hint = workspace
        .and_then(ServerWorkspace::latest_monitor)
        .and_then(|snap| snap.cpu_percent)
        .map(|v| format!("{v:.0}%"));
    let server_id = server.id;

    div()
        .id(gpui_kit::SharedString::from(format!("srv-row-{server_id}")))
        .w_full()
        .px(px(8.0))
        .py(px(6.0))
        .rounded(px(5.0))
        .border_1()
        .border_color(if is_active {
            rgba(0x7C87_F252)
        } else {
            rgba(0x0000_0000)
        })
        .when(is_active, |el| el.bg(t.bg_active()))
        .hover(|s| if is_active { s } else { s.bg(t.bg_hover()) })
        .cursor_pointer()
        .flex()
        .items_center()
        .gap(px(8.0))
        .on_click(cx.listener(move |this, _, _window, cx| {
            this.select_server(server_id, cx);
        }))
        // Status dot
        .child(
            div()
                .w(px(6.0))
                .h(px(6.0))
                .rounded_full()
                .flex_none()
                .bg(dot_color),
        )
        // Name + host
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(1.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(5.0))
                        .min_w_0()
                        .child(
                            div()
                                .truncate()
                                .text_size(px(12.5))
                                .font_weight(if is_active {
                                    gpui_kit::FontWeight::SEMIBOLD
                                } else {
                                    gpui_kit::FontWeight::MEDIUM
                                })
                                .text_color(if is_active {
                                    rgb(0xFFFFFF).into()
                                } else {
                                    t.text_primary()
                                })
                                .child(server.name.clone()),
                        )
                        .when(has_agent, |el| {
                            el.child(
                                div()
                                    .flex_none()
                                    .px(px(4.0))
                                    .rounded(px(3.0))
                                    .bg(t.agent_soft())
                                    .border_1()
                                    .border_color(rgba(0xA78B_FA66))
                                    .text_size(px(9.0))
                                    .font_weight(gpui_kit::FontWeight::BOLD)
                                    .text_color(t.agent())
                                    .child("AI"),
                            )
                        }),
                )
                .child(
                    div()
                        .truncate()
                        .text_size(px(10.5))
                        .text_color(t.text_muted())
                        .child(format!("{}@{}:{}", server.user, server.host, server.port)),
                ),
        )
        .when_some(cpu_hint, |el, pct| {
            el.child(
                div()
                    .flex_none()
                    .text_size(px(10.5))
                    .text_color(t.text_secondary())
                    .child(pct),
            )
        })
}
