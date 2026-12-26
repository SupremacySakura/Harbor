use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, Textarea};
use gpui_kit::component::{Disableable as _, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, div, px, rgb, rgba,
};
use harbor_app_core::SshConfigImportStatus;
use opspilot_domain::AuthType;

use crate::state::{ConfirmTarget, ModalState, PendingEditorAction, ServerFormModal, WorkspaceTab};
use crate::theme::HarborTheme;
use crate::ui::app_view::HarborApp;

pub fn render_modal_overlay(
    app: &HarborApp,
    cx: &mut Context<HarborApp>,
) -> Option<impl IntoElement + use<>> {
    let modal = app.modal.as_ref()?;
    let t = HarborTheme::obsidian();

    let content = match modal {
        ModalState::ServerForm(form) => render_server_form(form, t, cx).into_any_element(),
        ModalState::HostKey(hk) => render_host_key_modal(hk, t, cx).into_any_element(),
        ModalState::SshImport(imp) => render_ssh_import_modal(imp, t, cx).into_any_element(),
        ModalState::DirtyEditorConfirm {
            server_id,
            file_name,
            action,
        } => {
            let sid = *server_id;
            let action_discard = action.clone();
            let action_save = action.clone();
            let body = match action {
                PendingEditorAction::CloseEditor => {
                    format!("文件「{file_name}」有未保存的修改，返回目录前是否保存？")
                }
                PendingEditorAction::OpenFile {
                    file_name: next_name,
                    ..
                } => format!("文件「{file_name}」有未保存的修改，打开「{next_name}」前是否保存？"),
            };
            modal_shell("未保存的修改", px(440.0), t, cx)
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(t.text_secondary())
                        .child(body),
                )
                .child(
                    modal_footer(t)
                        .child(
                            Button::new("dirty-cancel-btn")
                                .secondary()
                                .small()
                                .label("取消")
                                .on_click(cx.listener(|this, _, _window, cx| {
                                    this.close_modal(cx);
                                })),
                        )
                        .child(
                            Button::new("dirty-discard-btn")
                                .danger()
                                .small()
                                .label("放弃修改")
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.discard_editor_and_continue(
                                        sid,
                                        action_discard.clone(),
                                        window,
                                        cx,
                                    );
                                })),
                        )
                        .child(
                            Button::new("dirty-save-btn")
                                .primary()
                                .small()
                                .label("保存并继续")
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.save_editor_and_continue(
                                        sid,
                                        action_save.clone(),
                                        window,
                                        cx,
                                    );
                                })),
                        ),
                )
                .into_any_element()
        }
        ModalState::PasteConfirm {
            server_id,
            session_id,
            text,
            lines,
            bytes,
        } => {
            let sid_srv = *server_id;
            let sid = *session_id;
            let paste_text = text.clone();
            modal_shell("确认粘贴内容", px(460.0), t, cx)
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(t.text_secondary())
                        .child(format!(
                            "即将向远程终端发送 {lines} 行（{bytes} 字节）内容，多行粘贴可能立即执行多条命令。"
                        )),
                )
                .child(
                    div()
                        .p(px(10.0))
                        .rounded(px(5.0))
                        .bg(t.bg_term())
                        .border_1()
                        .border_color(t.border())
                        .max_h(px(140.0))
                        .overflow_hidden()
                        .text_size(px(11.0))
                        .text_color(t.text_muted())
                        .child(
                            text.chars().take(400).collect::<String>()
                                + if text.chars().count() > 400 { "…" } else { "" },
                        ),
                )
                .child(
                    modal_footer(t)
                        .child(
                            Button::new("paste-cancel-btn")
                                .secondary()
                                .small()
                                .label("取消")
                                .on_click(cx.listener(|this, _, _window, cx| {
                                    this.close_modal(cx);
                                })),
                        )
                        .child(
                            Button::new("paste-confirm-btn")
                                .danger()
                                .small()
                                .label("确认粘贴")
                                .on_click(cx.listener(move |this, _, _window, cx| {
                                    this.confirm_terminal_paste(
                                        sid_srv,
                                        sid,
                                        paste_text.clone(),
                                        cx,
                                    );
                                })),
                        ),
                )
                .into_any_element()
        }
        ModalState::ConfirmDelete(target) => {
            let (title, body, btn_label, target_clone) = match target {
                ConfirmTarget::DeleteServer { name, .. } => (
                    "删除服务器",
                    format!(
                        "确定删除服务器「{name}」吗？其凭据也会从系统凭据库中移除，该操作不可恢复。"
                    ),
                    "确认删除",
                    target.clone(),
                ),
                ConfirmTarget::DeleteRemoteFile { path, .. } => (
                    "删除远程文件",
                    format!("确定永久删除远程路径「{path}」吗？"),
                    "删除文件",
                    target.clone(),
                ),
            };
            modal_shell(title, px(440.0), t, cx)
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(t.text_secondary())
                        .child(body),
                )
                .child(
                    modal_footer(t)
                        .child(
                            Button::new("del-cancel-btn")
                                .secondary()
                                .small()
                                .label("取消")
                                .on_click(cx.listener(|this, _, _window, cx| {
                                    this.close_modal(cx);
                                })),
                        )
                        .child(
                            Button::new("del-confirm-btn")
                                .danger()
                                .small()
                                .label(btn_label)
                                .on_click(cx.listener(move |this, _, _window, cx| {
                                    this.execute_confirm_delete(target_clone.clone(), cx);
                                })),
                        ),
                )
                .into_any_element()
        }
        ModalState::TextPrompt {
            title,
            submit_label,
            kind,
            input,
            error,
        } => {
            let kind_clone = kind.clone();
            let submit = submit_label.clone();
            modal_shell(title, px(420.0), t, cx)
                .child(
                    div()
                        .bg(t.bg_app())
                        .border_1()
                        .border_color(t.border_strong())
                        .rounded(px(5.0))
                        .px(px(8.0))
                        .py(px(4.0))
                        .child(Input::new(input).appearance(false).bordered(false)),
                )
                .when_some(error.clone(), |el, msg| {
                    el.child(div().text_size(px(11.5)).text_color(t.danger()).child(msg))
                })
                .child(
                    modal_footer(t)
                        .child(
                            Button::new("prompt-cancel-btn")
                                .secondary()
                                .small()
                                .label("取消")
                                .on_click(cx.listener(|this, _, _window, cx| {
                                    this.close_modal(cx);
                                })),
                        )
                        .child(
                            Button::new("prompt-submit-btn")
                                .primary()
                                .small()
                                .label(submit)
                                .on_click(cx.listener(move |this, _, _window, cx| {
                                    this.submit_text_prompt(kind_clone.clone(), cx);
                                })),
                        ),
                )
                .into_any_element()
        }
        ModalState::CommandPalette { query_input } => {
            render_command_palette(app, query_input, t, cx).into_any_element()
        }
        ModalState::CommandHistory {
            server_id,
            session_id,
            query_input,
        } => render_command_history(app, *server_id, *session_id, query_input, t, cx)
            .into_any_element(),
    };

    Some(
        div()
            .id("harbor-modal-backdrop")
            .absolute()
            .inset_0()
            .bg(rgba(0x0000_0099))
            .flex()
            .items_start()
            .justify_center()
            .pt(px(88.0))
            .on_click(cx.listener(|this, _, _window, cx| {
                this.close_modal(cx);
            }))
            .child(
                div()
                    .id("harbor-modal-card-stop")
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(content),
            ),
    )
}

fn modal_shell(
    title: &str,
    width: gpui_kit::Pixels,
    t: HarborTheme,
    cx: &mut Context<HarborApp>,
) -> gpui_kit::Div {
    div()
        .w(width)
        .bg(t.bg_modal())
        .border_1()
        .border_color(t.border_strong())
        .rounded(px(9.0))
        .p(px(16.0))
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(14.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(t.text_primary())
                        .child(title.to_owned()),
                )
                .child(
                    Button::new("modal-close-x")
                        .ghost()
                        .xsmall()
                        .label("×")
                        .on_click(cx.listener(|this, _, _window, cx| {
                            this.close_modal(cx);
                        })),
                ),
        )
}

fn modal_footer(t: HarborTheme) -> gpui_kit::Div {
    div()
        .pt(px(8.0))
        .border_t_1()
        .border_color(t.border())
        .flex()
        .items_center()
        .justify_end()
        .gap(px(8.0))
}

fn labeled_field(
    label: &str,
    input: &gpui_kit::Entity<gpui_kit::component::input::InputState>,
    t: HarborTheme,
) -> gpui_kit::Div {
    div()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(
            div()
                .text_size(px(11.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(t.text_secondary())
                .child(label.to_owned()),
        )
        .child(
            div()
                .h(px(32.0))
                .bg(t.bg_app())
                .border_1()
                .border_color(t.border_strong())
                .rounded(px(5.0))
                .px(px(8.0))
                .flex()
                .items_center()
                .child(Input::new(input).appearance(false).bordered(false)),
        )
}

fn render_server_form(
    form: &ServerFormModal,
    t: HarborTheme,
    cx: &mut Context<HarborApp>,
) -> impl IntoElement {
    let title = if form.editing_id.is_some() {
        "编辑服务器"
    } else {
        "添加服务器"
    };
    let is_password = form.auth_type == AuthType::Password;
    let cred_label = if form.editing_id.is_some() {
        if is_password {
            "新密码（留空则保留凭据库中的现有密码）"
        } else {
            "新私钥内容（留空则保留现有私钥）"
        }
    } else if is_password {
        "SSH 密码（仅存入系统凭据库 Keychain）"
    } else {
        "SSH 私钥内容（仅存入系统凭据库 Keychain）"
    };

    modal_shell(title, px(520.0), t, cx)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(labeled_field("名称", &form.name_input, t))
                .child(
                    div()
                        .flex()
                        .gap(px(8.0))
                        .child(div().flex_1().child(labeled_field(
                            "主机 / IP",
                            &form.host_input,
                            t,
                        )))
                        .child(
                            div()
                                .w(px(96.0))
                                .child(labeled_field("端口", &form.port_input, t)),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(8.0))
                        .child(
                            div()
                                .flex_1()
                                .child(labeled_field("用户名", &form.user_input, t)),
                        )
                        .child(div().flex_1().child(labeled_field(
                            "分组（可选）",
                            &form.group_input,
                            t,
                        ))),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            Button::new("auth-type-pw")
                                .small()
                                .when(is_password, |b| b.primary())
                                .when(!is_password, |b| b.secondary())
                                .label("密码认证")
                                .on_click(cx.listener(|this, _, _window, cx| {
                                    this.set_form_auth_type(AuthType::Password, cx);
                                })),
                        )
                        .child(
                            Button::new("auth-type-key")
                                .small()
                                .when(!is_password, |b| b.primary())
                                .when(is_password, |b| b.secondary())
                                .label("私钥认证")
                                .on_click(cx.listener(|this, _, _window, cx| {
                                    this.set_form_auth_type(AuthType::Key, cx);
                                })),
                        )
                        .child(
                            Button::new("fav-toggle-btn")
                                .small()
                                .ml_auto()
                                .when(form.favorite, |b| b.primary())
                                .when(!form.favorite, |b| b.secondary())
                                .label(if form.favorite {
                                    "★ 已收藏"
                                } else {
                                    "☆ 收藏"
                                })
                                .on_click(cx.listener(|this, _, _window, cx| {
                                    this.toggle_form_favorite(cx);
                                })),
                        ),
                )
                .child(if is_password {
                    labeled_field(cred_label, &form.password_input, t).into_any_element()
                } else {
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(t.text_secondary())
                                        .child(cred_label.to_owned()),
                                )
                                .child(
                                    Button::new("import-priv-key-btn")
                                        .secondary()
                                        .xsmall()
                                        .label("从本地私钥文件导入")
                                        .on_click(cx.listener(|this, _, _window, cx| {
                                            this.pick_private_key_file(cx);
                                        })),
                                ),
                        )
                        .child(
                            div()
                                .h(px(120.0))
                                .bg(t.bg_app())
                                .border_1()
                                .border_color(t.border_strong())
                                .rounded(px(5.0))
                                .px(px(8.0))
                                .py(px(6.0))
                                .overflow_hidden()
                                .child(
                                    Textarea::new(&form.private_key_input)
                                        .appearance(false)
                                        .bordered(false)
                                        .h_full()
                                        .text_size(px(11.5))
                                        .font_family("JetBrains Mono"),
                                ),
                        )
                        .into_any_element()
                })
                .when_some(form.error.clone(), |el, msg| {
                    el.child(
                        div()
                            .px(px(10.0))
                            .py(px(6.0))
                            .rounded(px(5.0))
                            .bg(t.danger_soft())
                            .text_size(px(11.5))
                            .text_color(t.danger())
                            .child(msg),
                    )
                }),
        )
        .child(
            modal_footer(t)
                .child(
                    Button::new("srv-form-cancel")
                        .secondary()
                        .small()
                        .label("取消")
                        .on_click(cx.listener(|this, _, _window, cx| {
                            this.close_modal(cx);
                        })),
                )
                .child(
                    Button::new("srv-form-save")
                        .primary()
                        .small()
                        .loading(form.saving)
                        .label("保存")
                        .on_click(cx.listener(|this, _, _window, cx| {
                            this.submit_server_form(cx);
                        })),
                ),
        )
}

fn render_host_key_modal(
    hk: &crate::state::PendingHostKey,
    t: HarborTheme,
    cx: &mut Context<HarborApp>,
) -> impl IntoElement {
    let title = if hk.is_changed {
        "⚠ 主机指纹已变化（连接已阻断）"
    } else {
        "验证 SSH 主机指纹"
    };
    let accent_bg = if hk.is_changed {
        t.danger_soft()
    } else {
        t.warn_soft()
    };
    let accent_fg = if hk.is_changed { t.danger() } else { t.warn() };
    let hk_accept = hk.clone();

    modal_shell(title, px(500.0), t, cx)
        .child(
            div()
                .p(px(10.0))
                .rounded(px(6.0))
                .bg(accent_bg)
                .text_size(px(12.0))
                .text_color(accent_fg)
                .child(if hk.is_changed {
                    "检测到服务器主机公钥与先前信任的指纹不一致！这可能意味着中间人攻击或服务器重装。确认安全前请勿继续。"
                } else {
                    "首次连接此服务器，Harbor 默认阻断未知主机指纹。请核对以下 SHA-256 指纹后再信任。"
                }),
        )
        .child(
            div()
                .p(px(10.0))
                .rounded(px(6.0))
                .bg(t.bg_term())
                .border_1()
                .border_color(t.border())
                .flex()
                .flex_col()
                .gap(px(6.0))
                .text_size(px(11.5))
                .child(
                    div()
                        .text_color(t.text_secondary())
                        .child(format!("服务器：{} ({}:{})", hk.server_name, hk.host, hk.port)),
                )
                .when_some(hk.algorithm.clone(), |el, alg| {
                    el.child(div().text_color(t.text_muted()).child(format!("算法：{alg}")))
                })
                .when_some(hk.expected_sha256.clone(), |el, expected| {
                    el.child(
                        div()
                            .text_color(t.text_muted())
                            .child(format!("历史指纹：{expected}")),
                    )
                })
                .child(
                    div()
                        .text_color(t.cyan())
                        .font_weight(FontWeight::MEDIUM)
                        .child(format!("当前指纹：{}", hk.sha256)),
                ),
        )
        .child(
            modal_footer(t)
                .child(
                    Button::new("hk-reject-btn")
                        .secondary()
                        .small()
                        .label("拒绝连接")
                        .on_click(cx.listener(|this, _, _window, cx| {
                            this.reject_host_key(cx);
                        })),
                )
                .child(
                    Button::new("hk-trust-btn")
                        .when(hk.is_changed, |b| b.danger())
                        .when(!hk.is_changed, |b| b.primary())
                        .small()
                        .label("信任并继续")
                        .on_click(cx.listener(move |this, _, _window, cx| {
                            this.trust_host_key_and_connect(hk_accept.clone(), cx);
                        })),
                ),
        )
}

fn render_ssh_import_modal(
    imp: &crate::state::SshImportModal,
    t: HarborTheme,
    cx: &mut Context<HarborApp>,
) -> impl IntoElement {
    let mut list = div()
        .id("ssh-import-list")
        .max_h(px(300.0))
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(px(4.0));

    if imp.loading {
        list = list.child(
            div()
                .py(px(24.0))
                .text_size(px(12.0))
                .text_color(t.text_muted())
                .child("正在扫描 ~/.ssh/config …"),
        );
    } else if let Some(preview) = &imp.preview {
        if preview.items.is_empty() {
            list = list.child(
                div()
                    .py(px(20.0))
                    .text_size(px(12.0))
                    .text_color(t.text_muted())
                    .child("未发现可导入的主机条目"),
            );
        } else {
            for item in &preview.items {
                let is_ready = matches!(item.status, SshConfigImportStatus::Ready);
                let selected = imp.selected_ids.contains(&item.id);
                let item_id = item.id;
                let badge = match item.status {
                    SshConfigImportStatus::Ready => ("可导入", t.ok()),
                    SshConfigImportStatus::Existing => ("已存在", t.text_muted()),
                    SshConfigImportStatus::DuplicateInBatch => ("重复", t.warn()),
                    SshConfigImportStatus::Unsupported => ("不支持", t.danger()),
                };
                list = list.child(
                    div()
                        .id(gpui_kit::SharedString::from(format!("imp-item-{item_id}")))
                        .px(px(10.0))
                        .py(px(7.0))
                        .rounded(px(5.0))
                        .border_1()
                        .border_color(if selected {
                            rgba(0x7C87_F266).into()
                        } else {
                            t.border()
                        })
                        .bg(if selected {
                            t.accent_soft()
                        } else {
                            t.bg_app()
                        })
                        .when(is_ready, |el| el.cursor_pointer())
                        .flex()
                        .items_center()
                        .justify_between()
                        .on_click(cx.listener(move |this, _, _window, cx| {
                            if is_ready {
                                this.toggle_ssh_import_row(item_id, cx);
                            }
                        }))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_size(px(12.5))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(t.text_primary())
                                        .child(format!(
                                            "{} {}",
                                            if selected { "☑" } else { "☐" },
                                            item.alias
                                        )),
                                )
                                .child(div().text_size(px(10.5)).text_color(t.text_muted()).child(
                                    format!("{}@{}:{}", item.username, item.host, item.port),
                                )),
                        )
                        .child(div().text_size(px(11.0)).text_color(badge.1).child(badge.0)),
                );
            }
        }
    }

    let selected_count = imp.selected_ids.len();

    modal_shell("导入 SSH Config", px(540.0), t, cx)
        .when_some(imp.error.clone(), |el, msg| {
            el.child(
                div()
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(px(5.0))
                    .bg(t.danger_soft())
                    .text_size(px(11.5))
                    .text_color(t.danger())
                    .child(msg),
            )
        })
        .child(list)
        .child(
            modal_footer(t)
                .child(
                    Button::new("imp-cancel-btn")
                        .secondary()
                        .small()
                        .label("取消")
                        .on_click(cx.listener(|this, _, _window, cx| {
                            this.close_modal(cx);
                        })),
                )
                .child(
                    Button::new("imp-apply-btn")
                        .primary()
                        .small()
                        .disabled(selected_count == 0 || imp.loading)
                        .label(format!("导入所选 ({selected_count})"))
                        .on_click(cx.listener(|this, _, _window, cx| {
                            this.apply_ssh_import(cx);
                        })),
                ),
        )
}

fn render_command_palette(
    app: &HarborApp,
    query_input: &gpui_kit::Entity<gpui_kit::component::input::InputState>,
    t: HarborTheme,
    cx: &mut Context<HarborApp>,
) -> impl IntoElement {
    let query = query_input.read(cx).value().trim().to_ascii_lowercase();
    let mut items = div()
        .id("cmd-palette-list")
        .max_h(px(320.0))
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(px(2.0));

    let mut rows: Vec<gpui_kit::AnyElement> = Vec::new();

    // Quick actions
    let active_srv = app.selected_server_id;
    let cli_enabled = app.cli_gate.is_enabled();

    type PaletteCallback =
        Box<dyn Fn(&mut HarborApp, &mut gpui_kit::Window, &mut Context<HarborApp>)>;

    let push_action = |rows: &mut Vec<gpui_kit::AnyElement>,
                       id: &'static str,
                       group: &str,
                       label: &str,
                       hint: &str,
                       on_pick: PaletteCallback,
                       cx: &mut Context<HarborApp>| {
        if !query.is_empty()
            && !label.to_ascii_lowercase().contains(&query)
            && !group.to_ascii_lowercase().contains(&query)
        {
            return;
        }
        rows.push(
            div()
                .id(id)
                .px(px(10.0))
                .py(px(8.0))
                .rounded(px(5.0))
                .hover(|s| s.bg(t.accent_soft()))
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_between()
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.close_modal(cx);
                    on_pick(this, window, cx);
                }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(t.text_muted())
                                .child(group.to_owned()),
                        )
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(t.text_primary())
                                .child(label.to_owned()),
                        ),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(t.text_muted())
                        .child(hint.to_owned()),
                )
                .into_any_element(),
        );
    };

    if let Some(sid) = active_srv {
        push_action(
            &mut rows,
            "pal-new-term",
            "终端",
            "新建 Shell 终端",
            "Terminal",
            Box::new(move |this, window, cx| {
                this.open_terminal_session(sid, None, false, None, window, cx);
            }),
            cx,
        );
        push_action(
            &mut rows,
            "pal-toggle-split",
            "视图",
            "切换左右分屏",
            "Split",
            Box::new(move |this, _window, cx| {
                this.toggle_split(sid, cx);
            }),
            cx,
        );
        push_action(
            &mut rows,
            "pal-tab-files",
            "视图",
            "切换到 SFTP 文件",
            "Files",
            Box::new(move |this, _window, cx| {
                this.set_active_tab(sid, WorkspaceTab::Files, cx);
            }),
            cx,
        );
        push_action(
            &mut rows,
            "pal-tab-monitor",
            "视图",
            "切换到系统监控",
            "Monitor",
            Box::new(move |this, _window, cx| {
                this.set_active_tab(sid, WorkspaceTab::Monitor, cx);
            }),
            cx,
        );
        push_action(
            &mut rows,
            "pal-tab-docker",
            "视图",
            "切换到 Docker",
            "Docker",
            Box::new(move |this, _window, cx| {
                this.set_active_tab(sid, WorkspaceTab::Docker, cx);
            }),
            cx,
        );
    }

    push_action(
        &mut rows,
        "pal-toggle-cli",
        "CLI",
        if cli_enabled {
            "禁用本地 CLI 控制"
        } else {
            "启用本地 CLI 控制"
        },
        "IPC",
        Box::new(move |this, _window, cx| {
            this.set_cli_control_enabled(!cli_enabled, cx);
        }),
        cx,
    );
    push_action(
        &mut rows,
        "pal-add-server",
        "服务器",
        "添加新服务器",
        "New",
        Box::new(|this, window, cx| {
            this.open_server_form(None, window, cx);
        }),
        cx,
    );

    items = items.children(rows);

    // Quick server switches
    for srv in &app.servers {
        if !query.is_empty()
            && !srv.name.to_ascii_lowercase().contains(&query)
            && !srv.host.to_ascii_lowercase().contains(&query)
        {
            continue;
        }
        let sid = srv.id;
        let name = srv.name.clone();
        let host = format!("{}@{}:{}", srv.user, srv.host, srv.port);
        items = items.child(
            div()
                .id(gpui_kit::SharedString::from(format!("pal-srv-{sid}")))
                .px(px(10.0))
                .py(px(8.0))
                .rounded(px(5.0))
                .hover(|s| s.bg(t.accent_soft()))
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_between()
                .on_click(cx.listener(move |this, _, _window, cx| {
                    this.close_modal(cx);
                    this.select_server(sid, cx);
                }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(t.cyan())
                                .child("服务器"),
                        )
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(t.text_primary())
                                .child(name),
                        ),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(t.text_muted())
                        .child(host),
                ),
        );
    }

    div()
        .w(px(520.0))
        .bg(t.bg_modal())
        .border_1()
        .border_color(t.border_strong())
        .rounded(px(9.0))
        .overflow_hidden()
        .flex()
        .flex_col()
        .child(
            div()
                .px(px(14.0))
                .py(px(10.0))
                .border_b_1()
                .border_color(t.border())
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .flex_1()
                        .child(Input::new(query_input).appearance(false).bordered(false)),
                )
                .child(
                    div()
                        .px(px(6.0))
                        .py(px(2.0))
                        .rounded(px(4.0))
                        .border_1()
                        .border_color(t.border_strong())
                        .text_size(px(10.0))
                        .text_color(t.text_muted())
                        .child("ESC"),
                ),
        )
        .child(div().p(px(6.0)).child(items))
}

fn render_command_history(
    app: &HarborApp,
    server_id: opspilot_domain::Id,
    session_id: opspilot_domain::Id,
    query_input: &gpui_kit::Entity<gpui_kit::component::input::InputState>,
    t: HarborTheme,
    cx: &mut Context<HarborApp>,
) -> impl IntoElement {
    let query = query_input.read(cx).value().to_string();
    let entries = app.command_history.search(&server_id.to_string(), &query);

    let mut list = div()
        .id("cmd-history-list")
        .max_h(px(300.0))
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(px(2.0));

    if entries.is_empty() {
        list = list.child(
            div()
                .px(px(12.0))
                .py(px(20.0))
                .text_size(px(12.0))
                .text_color(t.text_muted())
                .child("暂无匹配的命令历史"),
        );
    } else {
        for (idx, entry) in entries.into_iter().take(50).enumerate() {
            let cmd = entry.command;
            let cmd_send = cmd.clone();
            list = list.child(
                div()
                    .id(("hist-item", idx))
                    .px(px(10.0))
                    .py(px(7.0))
                    .rounded(px(5.0))
                    .hover(|s| s.bg(t.accent_soft()))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .justify_between()
                    .on_click(cx.listener(move |this, _, _window, cx| {
                        this.close_modal(cx);
                        this.insert_command_into_terminal(
                            server_id,
                            session_id,
                            cmd_send.clone(),
                            cx,
                        );
                    }))
                    .child(
                        div()
                            .truncate()
                            .text_size(px(12.0))
                            .text_color(rgb(0xFFFFFF))
                            .child(cmd),
                    ),
            );
        }
    }

    div()
        .w(px(520.0))
        .bg(t.bg_modal())
        .border_1()
        .border_color(t.border_strong())
        .rounded(px(9.0))
        .overflow_hidden()
        .flex()
        .flex_col()
        .child(
            div()
                .px(px(14.0))
                .py(px(10.0))
                .border_b_1()
                .border_color(t.border())
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(div().text_size(px(11.0)).text_color(t.cyan()).child("⌃R"))
                .child(
                    div()
                        .flex_1()
                        .child(Input::new(query_input).appearance(false).bordered(false)),
                )
                .child(
                    div()
                        .px(px(6.0))
                        .py(px(2.0))
                        .rounded(px(4.0))
                        .border_1()
                        .border_color(t.border_strong())
                        .text_size(px(10.0))
                        .text_color(t.text_muted())
                        .child("ESC"),
                ),
        )
        .child(div().p(px(6.0)).child(list))
}
