use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, div, px, relative, rgba,
};
use opspilot_domain::Id;

use crate::state::{ConnectionStatus, ServerWorkspace, format_bytes, format_uptime};
use crate::theme::HarborTheme;
use crate::ui::app_view::HarborApp;

pub fn render_monitor_pane(
    _server_id: Id,
    workspace: &ServerWorkspace,
    _cx: &mut Context<HarborApp>,
) -> impl IntoElement {
    let t = HarborTheme::obsidian();
    let is_connected = matches!(workspace.status, ConnectionStatus::Ready);

    if !is_connected {
        return div()
            .size_full()
            .bg(t.bg_app())
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(12.0))
            .text_color(t.text_muted())
            .child("连接服务器后每 2 秒自动采集系统指标与进程排行")
            .into_any_element();
    }

    let latest = workspace.latest_monitor();
    let cpu_val = latest.and_then(|s| s.cpu_percent);
    let mem_metric = latest.and_then(|s| s.memory.as_ref());
    let mem_pct = mem_metric.and_then(|m| {
        (m.total_bytes > 0).then_some((m.used_bytes as f64 / m.total_bytes as f64) * 100.0)
    });
    let mem_sub = mem_metric
        .map(|m| {
            format!(
                "{} / {}",
                format_bytes(m.used_bytes),
                format_bytes(m.total_bytes)
            )
        })
        .unwrap_or_else(|| "--".to_owned());

    let disk_metric = latest.and_then(|s| s.disk.as_ref());
    let disk_pct = disk_metric.and_then(|d| {
        (d.total_bytes > 0).then_some((d.used_bytes as f64 / d.total_bytes as f64) * 100.0)
    });
    let disk_sub = disk_metric
        .map(|d| {
            format!(
                "{} / {}",
                format_bytes(d.used_bytes),
                format_bytes(d.total_bytes)
            )
        })
        .unwrap_or_else(|| "--".to_owned());

    let load_metric = latest.and_then(|s| s.load.as_ref());
    let load_val = load_metric
        .map(|l| format!("{:.2}", l.one))
        .unwrap_or_else(|| "--".to_owned());
    let load_sub = load_metric
        .map(|l| format!("5m {:.2} · 15m {:.2}", l.five, l.fifteen))
        .unwrap_or_else(|| "--".to_owned());

    let uptime_val = format_uptime(latest.and_then(|s| s.uptime_seconds));

    // Recent trend values (last 40 samples).
    let cpu_trend: Vec<f64> = workspace
        .monitor_history
        .iter()
        .rev()
        .take(40)
        .rev()
        .map(|s| s.cpu_percent.unwrap_or(0.0).clamp(0.0, 100.0))
        .collect();
    let mem_trend: Vec<f64> = workspace
        .monitor_history
        .iter()
        .rev()
        .take(40)
        .rev()
        .map(|s| {
            s.memory
                .as_ref()
                .and_then(|m| {
                    (m.total_bytes > 0).then(|| {
                        ((m.used_bytes as f64 / m.total_bytes as f64) * 100.0).clamp(0.0, 100.0)
                    })
                })
                .unwrap_or(0.0)
        })
        .collect();

    let mut content = div()
        .id("monitor-scroll-wrap")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .p(px(12.0))
        .flex()
        .flex_col()
        .gap(px(12.0));

    if let Some(err) = &workspace.monitor_error {
        content = content.child(
            div()
                .px(px(10.0))
                .py(px(6.0))
                .rounded(px(5.0))
                .bg(t.danger_soft())
                .text_size(px(11.5))
                .text_color(t.danger())
                .child(format!("采集异常：{err}")),
        );
    }

    // 5 KPI cards in two responsive rows
    content = content
        .child(
            div()
                .flex()
                .gap(px(10.0))
                .child(kpi_card(
                    "CPU 使用率",
                    cpu_val
                        .map(|v| format!("{v:.1}%"))
                        .unwrap_or_else(|| "预热中".to_owned()),
                    format!("{} 个采样点", workspace.monitor_history.len()),
                    cpu_val,
                    t.cyan(),
                    t,
                ))
                .child(kpi_card(
                    "内存使用率",
                    mem_pct
                        .map(|v| format!("{v:.1}%"))
                        .unwrap_or_else(|| "--".to_owned()),
                    mem_sub,
                    mem_pct,
                    t.accent_bright(),
                    t,
                ))
                .child(kpi_card(
                    "磁盘使用率",
                    disk_pct
                        .map(|v| format!("{v:.1}%"))
                        .unwrap_or_else(|| "--".to_owned()),
                    disk_sub,
                    disk_pct,
                    t.ok(),
                    t,
                )),
        )
        .child(
            div()
                .flex()
                .gap(px(10.0))
                .child(kpi_card("Load 1m", load_val, load_sub, None, t.warn(), t))
                .child(kpi_card(
                    "运行时间",
                    uptime_val,
                    "每 2s 自动刷新".to_owned(),
                    None,
                    t.text_primary(),
                    t,
                )),
        )
        // 5-minute trend sparkline bars
        .child(
            div()
                .flex()
                .gap(px(10.0))
                .child(trend_card(
                    "CPU 趋势（最近 5 分钟）",
                    &cpu_trend,
                    t.cyan(),
                    t,
                ))
                .child(trend_card(
                    "内存趋势（最近 5 分钟）",
                    &mem_trend,
                    t.accent_bright(),
                    t,
                )),
        );

    // Top 10 processes table
    let mut proc_table = div()
        .rounded(px(7.0))
        .border_1()
        .border_color(t.border())
        .bg(t.bg_elevated())
        .overflow_hidden()
        .flex()
        .flex_col()
        .child(
            div()
                .px(px(12.0))
                .py(px(7.0))
                .border_b_1()
                .border_color(t.border())
                .flex()
                .items_center()
                .justify_between()
                .text_size(px(10.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(t.text_muted())
                .child("TOP 10 进程")
                .child(
                    div().text_color(t.text_muted()).child(
                        latest
                            .map(|s| s.timestamp.clone())
                            .unwrap_or_else(|| "等待采样".to_owned()),
                    ),
                ),
        )
        .child(
            div()
                .px(px(12.0))
                .py(px(5.0))
                .border_b_1()
                .border_color(rgba(0xFFFF_FF0C))
                .flex()
                .gap(px(8.0))
                .text_size(px(10.5))
                .text_color(t.text_muted())
                .child(div().w(px(54.0)).child("PID"))
                .child(div().w(px(76.0)).child("用户"))
                .child(div().flex_1().child("命令"))
                .child(div().w(px(60.0)).flex().justify_end().child("CPU %"))
                .child(div().w(px(60.0)).flex().justify_end().child("MEM %")),
        );

    if let Some(snap) = latest
        && !snap.top_processes.is_empty()
    {
        for proc_item in snap.top_processes.iter().take(10) {
            proc_table = proc_table.child(
                div()
                    .px(px(12.0))
                    .py(px(5.0))
                    .border_b_1()
                    .border_color(rgba(0xFFFF_FF08))
                    .flex()
                    .gap(px(8.0))
                    .text_size(px(11.5))
                    .child(
                        div()
                            .w(px(54.0))
                            .text_color(t.text_muted())
                            .child(format!("{}", proc_item.pid)),
                    )
                    .child(
                        div()
                            .w(px(76.0))
                            .truncate()
                            .text_color(t.text_secondary())
                            .child(proc_item.user.clone()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .text_color(t.text_primary())
                            .child(proc_item.name.clone()),
                    )
                    .child(
                        div()
                            .w(px(60.0))
                            .flex()
                            .justify_end()
                            .text_color(t.cyan())
                            .child(format!("{:.1}%", proc_item.cpu_percent)),
                    )
                    .child(
                        div()
                            .w(px(60.0))
                            .flex()
                            .justify_end()
                            .text_color(t.accent_bright())
                            .child(format!("{:.1}%", proc_item.memory_percent)),
                    ),
            );
        }
    } else {
        proc_table = proc_table.child(
            div()
                .px(px(12.0))
                .py(px(18.0))
                .text_size(px(11.5))
                .text_color(t.text_muted())
                .child("暂无进程采样数据"),
        );
    }

    content = content.child(proc_table);

    div()
        .size_full()
        .min_h_0()
        .bg(t.bg_app())
        .flex()
        .flex_col()
        .child(content)
        .into_any_element()
}

fn kpi_card(
    label: &str,
    value: String,
    sub: String,
    percent: Option<f64>,
    color: gpui_kit::Hsla,
    t: HarborTheme,
) -> impl IntoElement {
    div()
        .flex_1()
        .min_w_0()
        .p(px(10.0))
        .rounded(px(7.0))
        .bg(t.bg_elevated())
        .border_1()
        .border_color(t.border())
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(
            div()
                .text_size(px(10.5))
                .text_color(t.text_muted())
                .child(label.to_owned()),
        )
        .child(
            div()
                .text_size(px(18.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(t.text_primary())
                .child(value),
        )
        .when_some(percent, |el, pct| {
            let clamped = pct.clamp(0.0, 100.0);
            el.child(
                div()
                    .w_full()
                    .h(px(4.0))
                    .rounded(px(2.0))
                    .bg(rgba(0xFFFF_FF14))
                    .overflow_hidden()
                    .child(
                        div()
                            .h_full()
                            .w(relative((clamped / 100.0) as f32))
                            .bg(color),
                    ),
            )
        })
        .child(
            div()
                .truncate()
                .text_size(px(10.5))
                .text_color(t.text_muted())
                .child(sub),
        )
}

fn trend_card(
    title: &str,
    samples: &[f64],
    color: gpui_kit::Hsla,
    t: HarborTheme,
) -> impl IntoElement {
    let mut bars = div().w_full().h(px(52.0)).flex().items_end().gap(px(2.0));

    if samples.is_empty() {
        bars = bars.child(
            div()
                .text_size(px(11.0))
                .text_color(t.text_muted())
                .child("等待采样…"),
        );
    } else {
        for &val in samples {
            let height_ratio = (val / 100.0).clamp(0.04, 1.0) as f32;
            bars = bars.child(
                div()
                    .flex_1()
                    .h(relative(height_ratio))
                    .rounded(px(1.5))
                    .bg(color),
            );
        }
    }

    div()
        .flex_1()
        .min_w_0()
        .p(px(10.0))
        .rounded(px(7.0))
        .bg(t.bg_elevated())
        .border_1()
        .border_color(t.border())
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(
            div()
                .text_size(px(10.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(t.text_muted())
                .child(title.to_owned()),
        )
        .child(bars)
}
