use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Editor;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, div, px, rgba,
};
use opspilot_domain::Id;
use opspilot_ssh_core::RemoteFileKind;

use crate::state::{ConnectionStatus, ServerWorkspace, format_bytes, format_perms, parent_dir};
use crate::theme::HarborTheme;
use crate::ui::app_view::HarborApp;

pub fn render_files_pane(
    server_id: Id,
    workspace: &ServerWorkspace,
    cx: &mut Context<HarborApp>,
) -> impl IntoElement {
    let t = HarborTheme::obsidian();
    let is_connected = matches!(workspace.status, ConnectionStatus::Ready);

    if let Some(editor) = &workspace.editor {
        let filename = editor
            .path
            .rsplit('/')
            .next()
            .unwrap_or(&editor.path)
            .to_owned();
        let dirty = editor.dirty;
        let saving = editor.saving;
        let lang = editor.language.clone();
        let path_for_save = editor.path.clone();

        return div()
            .size_full()
            .min_h_0()
            .bg(t.bg_app())
            .flex()
            .flex_col()
            // Editor toolbar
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
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .min_w_0()
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(11.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(t.text_primary())
                                    .child(filename),
                            )
                            .child(
                                div()
                                    .px(px(5.0))
                                    .py(px(1.0))
                                    .rounded(px(3.0))
                                    .bg(t.cyan_soft())
                                    .text_size(px(10.0))
                                    .text_color(t.cyan())
                                    .child(lang),
                            )
                            .when(dirty, |el| {
                                el.child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(t.warn())
                                        .child("● 未保存"),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex_none()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                Button::new("editor-save-btn")
                                    .primary()
                                    .xsmall()
                                    .loading(saving)
                                    .label("保存 ⌘S")
                                    .on_click(cx.listener(move |this, _, _window, cx| {
                                        let _ = &path_for_save;
                                        this.save_remote_editor(server_id, cx);
                                    })),
                            )
                            .child(
                                Button::new("editor-close-btn")
                                    .ghost()
                                    .xsmall()
                                    .label("← 返回目录")
                                    .on_click(cx.listener(move |this, _, _window, cx| {
                                        this.request_close_remote_editor(server_id, cx);
                                    })),
                            ),
                    ),
            )
            // Full path hint
            .child(
                div()
                    .px(px(12.0))
                    .py(px(4.0))
                    .bg(t.bg_term_bar())
                    .border_b_1()
                    .border_color(t.border())
                    .text_size(px(10.5))
                    .text_color(t.text_muted())
                    .child(editor.path.clone()),
            )
            // Tree-sitter Code Editor
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .bg(t.bg_term())
                    .child(Editor::new(&editor.state).bordered(false).h_full()),
            )
            .into_any_element();
    }

    let current_dir = workspace.current_dir.clone();
    let up_dir = parent_dir(&current_dir);

    let toolbar = div()
        .h(px(34.0))
        .px(px(12.0))
        .bg(t.bg_subtle())
        .border_b_1()
        .border_color(t.border())
        .flex()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .min_w_0()
                .child(
                    div()
                        .px(px(5.0))
                        .py(px(1.0))
                        .rounded(px(3.0))
                        .bg(t.cyan_soft())
                        .text_size(px(10.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(t.cyan())
                        .child("SFTP"),
                )
                .child(
                    div()
                        .truncate()
                        .text_size(px(11.5))
                        .text_color(t.text_primary())
                        .child(current_dir.clone()),
                ),
        )
        .child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(4.0))
                .child(
                    Button::new("sftp-up-btn")
                        .ghost()
                        .xsmall()
                        .label(".. 上级")
                        .on_click(cx.listener(move |this, _, _window, cx| {
                            this.load_remote_dir(server_id, up_dir.clone(), cx);
                        })),
                )
                .child(
                    Button::new("sftp-refresh-btn")
                        .ghost()
                        .xsmall()
                        .loading(workspace.files_loading)
                        .label("刷新")
                        .on_click(cx.listener(move |this, _, _window, cx| {
                            this.load_remote_dir(server_id, current_dir.clone(), cx);
                        })),
                )
                .child(
                    Button::new("sftp-mkdir-btn")
                        .secondary()
                        .xsmall()
                        .label("新建文件夹")
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.open_mkdir_prompt(server_id, window, cx);
                        })),
                )
                .child(
                    Button::new("sftp-upload-btn")
                        .primary()
                        .xsmall()
                        .label("上传")
                        .on_click(cx.listener(move |this, _, _window, cx| {
                            this.pick_and_upload_files(server_id, cx);
                        })),
                ),
        );

    let body = if !is_connected {
        div()
            .flex_1()
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(12.0))
            .text_color(t.text_muted())
            .child("连接服务器后浏览 SFTP 文件并在线编辑")
            .into_any_element()
    } else if let Some(err) = &workspace.files_error {
        div()
            .flex_1()
            .p(px(16.0))
            .text_size(px(12.0))
            .text_color(t.danger())
            .child(format!("加载目录失败：{err}"))
            .into_any_element()
    } else if workspace.file_entries.is_empty() {
        div()
            .flex_1()
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(12.0))
            .text_color(t.text_muted())
            .child(if workspace.files_loading {
                "正在读取目录…"
            } else {
                "空目录"
            })
            .into_any_element()
    } else {
        let mut table = div()
            .id("sftp-entries-list")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col();

        // Header row
        table = table.child(
            div()
                .px(px(12.0))
                .py(px(6.0))
                .bg(t.bg_app())
                .border_b_1()
                .border_color(t.border())
                .flex()
                .items_center()
                .gap(px(8.0))
                .text_size(px(10.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(t.text_muted())
                .child(div().flex_1().child("名称"))
                .child(div().w(px(62.0)).child("大小"))
                .child(div().w(px(46.0)).child("权限"))
                .child(div().w(px(138.0)).flex().justify_end().child("操作")),
        );

        for (idx, entry) in workspace.file_entries.iter().enumerate() {
            let is_dir = matches!(entry.kind, RemoteFileKind::Directory);
            let entry_path = entry.path.clone();
            let entry_name = entry.name.clone();
            let entry_path_open = entry_path.clone();
            let entry_path_rename = entry_path.clone();
            let entry_name_rename = entry_name.clone();
            let entry_path_delete = entry_path.clone();
            let entry_name_delete = entry_name.clone();
            let entry_path_dl = entry_path.clone();
            let entry_name_dl = entry_name.clone();

            table = table.child(
                div()
                    .id(("sftp-row", idx))
                    .px(px(12.0))
                    .py(px(6.0))
                    .border_b_1()
                    .border_color(rgba(0xFFFF_FF0B))
                    .hover(|s| s.bg(t.bg_hover()))
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .text_size(px(12.0))
                    .child(
                        div()
                            .id(("sftp-open-name", idx))
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .cursor_pointer()
                            .hover(|s| s.text_color(t.cyan()))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                if is_dir {
                                    this.load_remote_dir(server_id, entry_path_open.clone(), cx);
                                } else {
                                    this.open_remote_file(
                                        server_id,
                                        entry_path_open.clone(),
                                        window,
                                        cx,
                                    );
                                }
                            }))
                            .child(
                                div()
                                    .flex_none()
                                    .text_size(px(11.0))
                                    .text_color(if is_dir { t.cyan() } else { t.text_muted() })
                                    .child(if is_dir { "▸" } else { "·" }),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_color(t.text_primary())
                                    .child(entry_name),
                            ),
                    )
                    .child(
                        div()
                            .w(px(62.0))
                            .text_size(px(11.0))
                            .text_color(t.text_secondary())
                            .child(if is_dir {
                                "--".to_owned()
                            } else {
                                format_bytes(entry.size)
                            }),
                    )
                    .child(
                        div()
                            .w(px(46.0))
                            .text_size(px(11.0))
                            .text_color(t.text_muted())
                            .child(format_perms(entry.permissions)),
                    )
                    .child(
                        div()
                            .w(px(138.0))
                            .flex()
                            .items_center()
                            .justify_end()
                            .gap(px(2.0))
                            .when(!is_dir, |el| {
                                el.child(
                                    Button::new(("sftp-dl", idx))
                                        .ghost()
                                        .xsmall()
                                        .label("下载")
                                        .on_click(cx.listener(move |this, _, _window, cx| {
                                            this.download_remote_file(
                                                server_id,
                                                entry_path_dl.clone(),
                                                entry_name_dl.clone(),
                                                cx,
                                            );
                                        })),
                                )
                            })
                            .child(
                                Button::new(("sftp-ren", idx))
                                    .ghost()
                                    .xsmall()
                                    .label("重命名")
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.open_rename_prompt(
                                            server_id,
                                            entry_path_rename.clone(),
                                            entry_name_rename.clone(),
                                            window,
                                            cx,
                                        );
                                    })),
                            )
                            .child(
                                Button::new(("sftp-del", idx))
                                    .ghost()
                                    .xsmall()
                                    .label("删")
                                    .on_click(cx.listener(move |this, _, _window, cx| {
                                        this.prompt_delete_remote_file(
                                            server_id,
                                            entry_path_delete.clone(),
                                            entry_name_delete.clone(),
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
