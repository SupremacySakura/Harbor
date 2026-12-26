use std::fmt::Write as _;

use harbor_ipc::{
    ControlCommand, DockerActionResponse, FileListResponse, FileReadResponse, FileWriteResponse,
    GroupSummary, ServerSummary, StatusResponse, TerminalInfo, TerminalReadResponse,
    TerminalWaitResponse,
};
use serde_json::Value;

/// Format a successful IPC response payload for either `--json` or human-readable output.
pub fn format_response(command: &ControlCommand, data: &Value, json: bool) -> String {
    if json {
        return format_pretty_json(data);
    }

    match command {
        ControlCommand::Status => format_status(data),
        ControlCommand::ServerList => format_server_list(data),
        ControlCommand::ServerAdd { .. } => format_server_saved("Added server", data),
        ControlCommand::ServerUpdate { .. } => format_server_saved("Updated server", data),
        ControlCommand::ServerDelete { server } => format_server_delete(server, data),
        ControlCommand::ServerConnect { server } => format_server_action("Connected", server, data),
        ControlCommand::ServerDisconnect { server } => {
            format_server_action("Disconnected", server, data)
        }
        ControlCommand::GroupList => format_group_list(data),
        ControlCommand::GroupAdd { .. } => format_group_add(data),
        ControlCommand::GroupDelete { group } => format_group_delete(group, data),
        ControlCommand::TerminalList { .. } => format_terminal_list(data),
        ControlCommand::TerminalOpen { .. } => format_terminal_info(data, "Opened terminal"),
        ControlCommand::TerminalSend { session_id, .. } => {
            format_simple_ack(&format!("Sent input to terminal {session_id}"), data)
        }
        ControlCommand::TerminalRead { .. } => format_terminal_read(data),
        ControlCommand::TerminalWait { .. } => format_terminal_wait(data),
        ControlCommand::TerminalClose { session_id } => {
            format_simple_ack(&format!("Closed terminal {session_id}"), data)
        }
        ControlCommand::TerminalFocus { session_id, .. } => {
            format_simple_ack(&format!("Focused terminal {session_id}"), data)
        }
        ControlCommand::FileList { .. } => format_file_list(data),
        ControlCommand::FileRead { .. } => format_file_read(data),
        ControlCommand::FileWrite { .. } => format_file_write(data),
        ControlCommand::MonitorSnapshot { server } => format_monitor(server, data),
        ControlCommand::DockerList { .. } => format_docker_list(data),
        ControlCommand::DockerLogs { .. } => format_docker_logs(data),
        ControlCommand::DockerAction { .. } => format_docker_action(data),
    }
}

/// Format a JSON value as pretty-printed JSON with a trailing newline.
pub fn format_pretty_json(data: &Value) -> String {
    let mut out = serde_json::to_string_pretty(data).unwrap_or_else(|_| data.to_string());
    out.push('\n');
    out
}

fn format_status(data: &Value) -> String {
    let Ok(status) = serde_json::from_value::<StatusResponse>(data.clone()) else {
        return format_pretty_json(data);
    };

    let cli_state = if status.cli_enabled {
        "enabled"
    } else {
        "disabled"
    };

    format!(
        "Harbor Desktop\n  App Version:        {}\n  Protocol Version:   {}\n  CLI Control:        {}\n  Endpoint:           {}\n  Active Clients:     {}\n  Connected Servers:  {}\n  Open Terminals:     {}\n",
        status.app_version,
        status.protocol_version,
        cli_state,
        status.endpoint,
        status.active_clients,
        status.connected_servers,
        status.open_terminals
    )
}

fn format_server_list(data: &Value) -> String {
    let Ok(servers) = serde_json::from_value::<Vec<ServerSummary>>(data.clone()) else {
        return format_pretty_json(data);
    };

    if servers.is_empty() {
        return "No servers configured.\n".to_owned();
    }

    let rows: Vec<Vec<String>> = servers
        .into_iter()
        .map(|s| {
            vec![
                s.id,
                s.name,
                format!("{}@{}:{}", s.user, s.host, s.port),
                s.auth_type,
                if s.has_credential {
                    "configured".to_owned()
                } else {
                    "pending".to_owned()
                },
                if s.connected {
                    "connected".to_owned()
                } else {
                    "disconnected".to_owned()
                },
                if s.favorite {
                    "*".to_owned()
                } else {
                    String::new()
                },
            ]
        })
        .collect();

    render_table(
        &["ID", "NAME", "TARGET", "AUTH", "CRED", "STATUS", "FAV"],
        &rows,
    )
}

fn format_server_saved(verb: &str, data: &Value) -> String {
    let Ok(server) = serde_json::from_value::<ServerSummary>(data.clone()) else {
        return format_pretty_json(data);
    };
    let mut out = format!(
        "{verb} {} ({})\n  Target:  {}@{}:{}\n  Auth:    {}\n  Cred:    {}\n",
        server.name,
        server.id,
        server.user,
        server.host,
        server.port,
        server.auth_type,
        if server.has_credential {
            "configured"
        } else {
            "pending"
        }
    );
    if let Some(group_id) = server.group_id.as_deref() {
        let _ = writeln!(out, "  Group:   {group_id}");
    }
    if server.favorite {
        out.push_str("  Fav:     yes\n");
    }
    if !server.has_credential {
        out.push_str(
            "  Note:    凭据待配置：请在 Harbor 桌面端为该服务器设置 Keychain 密码或私钥\n",
        );
    }
    out
}

fn format_server_delete(fallback_server: &str, data: &Value) -> String {
    let name = data
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or(fallback_server);
    let id = data.get("serverId").and_then(Value::as_str);
    let mut out = match id {
        Some(server_id) => format!("Deleted server {name} ({server_id})\n"),
        None => format!("Deleted server {name}\n"),
    };
    if let Some(warning) = data.get("warning").and_then(Value::as_str)
        && !warning.is_empty()
    {
        let _ = writeln!(out, "Warning: {warning}");
    }
    out
}

fn format_group_list(data: &Value) -> String {
    let Ok(groups) = serde_json::from_value::<Vec<GroupSummary>>(data.clone()) else {
        return format_pretty_json(data);
    };
    if groups.is_empty() {
        return "No groups configured.\n".to_owned();
    }
    let rows: Vec<Vec<String>> = groups
        .into_iter()
        .map(|g| vec![g.id, g.name, g.sort_order.to_string()])
        .collect();
    render_table(&["ID", "NAME", "SORT"], &rows)
}

fn format_group_add(data: &Value) -> String {
    let Ok(group) = serde_json::from_value::<GroupSummary>(data.clone()) else {
        return format_pretty_json(data);
    };
    format!(
        "Added group {} ({}) [sort: {}]\n",
        group.name, group.id, group.sort_order
    )
}

fn format_group_delete(fallback_group: &str, data: &Value) -> String {
    let name = data
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or(fallback_group);
    match data.get("groupId").and_then(Value::as_str) {
        Some(group_id) => format!("Deleted group {name} ({group_id})\n"),
        None => format!("Deleted group {name}\n"),
    }
}

fn format_server_action(verb: &str, fallback_server: &str, data: &Value) -> String {
    if let Ok(server) = serde_json::from_value::<ServerSummary>(data.clone()) {
        return format!(
            "{verb} {} ({}) - {}@{}:{}\n",
            server.name, server.id, server.user, server.host, server.port
        );
    }
    format_simple_ack(&format!("{verb} {fallback_server}"), data)
}

fn format_terminal_list(data: &Value) -> String {
    let Ok(terminals) = serde_json::from_value::<Vec<TerminalInfo>>(data.clone()) else {
        return format_pretty_json(data);
    };

    if terminals.is_empty() {
        return "No open terminal sessions.\n".to_owned();
    }

    let rows: Vec<Vec<String>> = terminals
        .into_iter()
        .map(|t| {
            let kind = match (t.is_agent, t.agent_name.as_deref()) {
                (true, Some(name)) => format!("agent({name})"),
                (true, None) => "agent".to_owned(),
                (false, _) => "human".to_owned(),
            };
            let state = if t.closed {
                "closed"
            } else if t.focused {
                "focused"
            } else {
                "open"
            };
            vec![
                t.session_id,
                t.server_name,
                t.title,
                kind,
                format!("{}x{}", t.cols, t.rows),
                state.to_owned(),
            ]
        })
        .collect();

    render_table(
        &["SESSION", "SERVER", "TITLE", "TYPE", "SIZE", "STATE"],
        &rows,
    )
}

fn format_terminal_info(data: &Value, prefix: &str) -> String {
    let Ok(t) = serde_json::from_value::<TerminalInfo>(data.clone()) else {
        return format_pretty_json(data);
    };
    let kind = match (t.is_agent, t.agent_name.as_deref()) {
        (true, Some(name)) => format!("agent({name})"),
        (true, None) => "agent".to_owned(),
        (false, _) => "human".to_owned(),
    };
    format!(
        "{prefix} {}\n  Server: {} ({})\n  Title:  {}\n  Type:   {}\n  Size:   {}x{}\n  Focus:  {}\n",
        t.session_id, t.server_name, t.server_id, t.title, kind, t.cols, t.rows, t.focused
    )
}

fn format_terminal_read(data: &Value) -> String {
    let Ok(resp) = serde_json::from_value::<TerminalReadResponse>(data.clone()) else {
        return format_pretty_json(data);
    };
    let mut out = resp.content;
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out
}

fn format_terminal_wait(data: &Value) -> String {
    let Ok(resp) = serde_json::from_value::<TerminalWaitResponse>(data.clone()) else {
        return format_pretty_json(data);
    };
    let outcome = if resp.matched {
        "matched"
    } else if resp.timed_out {
        "timed_out"
    } else if resp.idle_reached {
        "idle"
    } else if resp.closed {
        "closed"
    } else {
        "completed"
    };

    let mut out = format!(
        "Terminal {} wait: {} ({} ms)\n",
        resp.session_id, outcome, resp.elapsed_ms
    );
    if !resp.output.is_empty() {
        out.push_str(&resp.output);
        if !resp.output.ends_with('\n') {
            out.push('\n');
        }
    }
    out
}

fn format_file_list(data: &Value) -> String {
    let Ok(resp) = serde_json::from_value::<FileListResponse>(data.clone()) else {
        return format_pretty_json(data);
    };

    let mut out = format!("{} {}\n", resp.server_id, resp.path);
    if resp.entries.is_empty() {
        out.push_str("(empty directory)\n");
        return out;
    }

    let rows: Vec<Vec<String>> = resp
        .entries
        .into_iter()
        .map(|e| {
            vec![
                e.kind,
                e.mode.unwrap_or_else(|| "-".to_owned()),
                format_bytes(e.size),
                e.name,
            ]
        })
        .collect();

    out.push_str(&render_table(&["KIND", "MODE", "SIZE", "NAME"], &rows));
    out
}

fn format_file_read(data: &Value) -> String {
    let Ok(resp) = serde_json::from_value::<FileReadResponse>(data.clone()) else {
        return format_pretty_json(data);
    };
    let mut out = resp.content;
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out
}

fn format_file_write(data: &Value) -> String {
    let Ok(resp) = serde_json::from_value::<FileWriteResponse>(data.clone()) else {
        return format_pretty_json(data);
    };
    format!(
        "Wrote {} ({}) to {} [sha256: {}]\n",
        resp.path,
        format_bytes(resp.bytes_written),
        resp.server_id,
        resp.sha256
    )
}

fn format_monitor(server: &str, data: &Value) -> String {
    let Some(obj) = data.as_object() else {
        return format_pretty_json(data);
    };
    if !obj.contains_key("timestamp") && !obj.contains_key("cpuPercent") {
        return format_pretty_json(data);
    }

    let mut out = String::new();
    let _ = writeln!(out, "Monitor Snapshot ({server})");
    if let Some(ts) = obj.get("timestamp").and_then(Value::as_str) {
        let _ = writeln!(out, "  Timestamp:  {ts}");
    }
    if let Some(cpu) = obj.get("cpuPercent").and_then(Value::as_f64) {
        let _ = writeln!(out, "  CPU:        {cpu:.1}%");
    }
    if let Some(mem) = obj.get("memory").and_then(Value::as_object)
        && let (Some(used), Some(total)) = (
            mem.get("usedBytes").and_then(Value::as_u64),
            mem.get("totalBytes").and_then(Value::as_u64),
        )
    {
        let pct = percent_of(used, total);
        let _ = writeln!(
            out,
            "  Memory:     {} / {} ({pct:.1}%)",
            format_bytes(used),
            format_bytes(total)
        );
    }
    if let Some(disk) = obj.get("disk").and_then(Value::as_object)
        && let (Some(used), Some(total)) = (
            disk.get("usedBytes").and_then(Value::as_u64),
            disk.get("totalBytes").and_then(Value::as_u64),
        )
    {
        let mount = disk
            .get("mountPoint")
            .and_then(Value::as_str)
            .unwrap_or("/");
        let pct = percent_of(used, total);
        let _ = writeln!(
            out,
            "  Disk ({mount}):   {} / {} ({pct:.1}%)",
            format_bytes(used),
            format_bytes(total)
        );
    }
    if let Some(load) = obj.get("load").and_then(Value::as_object)
        && let (Some(one), Some(five), Some(fifteen)) = (
            load.get("one").and_then(Value::as_f64),
            load.get("five").and_then(Value::as_f64),
            load.get("fifteen").and_then(Value::as_f64),
        )
    {
        let _ = writeln!(out, "  Load:       {one:.2}  {five:.2}  {fifteen:.2}");
    }
    if let Some(uptime) = obj.get("uptimeSeconds").and_then(Value::as_u64) {
        let _ = writeln!(out, "  Uptime:     {}", format_duration_secs(uptime));
    }
    if let Some(unavail) = obj.get("unavailable").and_then(Value::as_array)
        && !unavail.is_empty()
    {
        let labels: Vec<&str> = unavail.iter().filter_map(Value::as_str).collect();
        if !labels.is_empty() {
            let _ = writeln!(out, "  Unavailable: {}", labels.join(", "));
        }
    }
    if let Some(procs) = obj.get("topProcesses").and_then(Value::as_array)
        && !procs.is_empty()
    {
        let rows: Vec<Vec<String>> = procs
            .iter()
            .filter_map(Value::as_object)
            .map(|p| {
                vec![
                    p.get("pid")
                        .and_then(Value::as_u64)
                        .map_or_else(|| "-".to_owned(), |v| v.to_string()),
                    p.get("user")
                        .and_then(Value::as_str)
                        .unwrap_or("-")
                        .to_owned(),
                    p.get("cpuPercent")
                        .and_then(Value::as_f64)
                        .map_or_else(|| "-".to_owned(), |v| format!("{v:.1}%")),
                    p.get("memoryPercent")
                        .and_then(Value::as_f64)
                        .map_or_else(|| "-".to_owned(), |v| format!("{v:.1}%")),
                    p.get("name")
                        .and_then(Value::as_str)
                        .unwrap_or("-")
                        .to_owned(),
                ]
            })
            .collect();
        if !rows.is_empty() {
            out.push('\n');
            out.push_str(&render_table(&["PID", "USER", "CPU", "MEM", "NAME"], &rows));
        }
    }
    out
}

fn format_docker_list(data: &Value) -> String {
    let containers = data
        .get("containers")
        .and_then(Value::as_array)
        .or_else(|| data.as_array());

    let Some(containers) = containers else {
        return format_pretty_json(data);
    };

    if containers.is_empty() {
        return "No Docker containers found.\n".to_owned();
    }

    let rows: Vec<Vec<String>> = containers
        .iter()
        .filter_map(Value::as_object)
        .map(|c| {
            let id = c
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("-")
                .chars()
                .take(12)
                .collect::<String>();
            let names = c
                .get("names")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join(",")
                })
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "-".to_owned());
            let image = c
                .get("image")
                .and_then(Value::as_str)
                .unwrap_or("-")
                .to_owned();
            let state = c
                .get("state")
                .and_then(Value::as_str)
                .unwrap_or("-")
                .to_owned();
            let status = c
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("-")
                .to_owned();
            let ports = c
                .get("ports")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .unwrap_or_default();
            vec![id, names, image, state, status, ports]
        })
        .collect();

    if rows.is_empty() {
        return format_pretty_json(data);
    }

    let mut out = render_table(&["ID", "NAME", "IMAGE", "STATE", "STATUS", "PORTS"], &rows);
    if let Some(warning) = data.get("startedAtWarning").and_then(Value::as_str)
        && !warning.is_empty()
    {
        let _ = writeln!(out, "Warning: {warning}");
    }
    out
}

fn format_docker_logs(data: &Value) -> String {
    let Some(obj) = data.as_object() else {
        return format_pretty_json(data);
    };
    let stdout = obj.get("stdout").and_then(Value::as_str);
    let stderr = obj.get("stderr").and_then(Value::as_str);
    if stdout.is_none() && stderr.is_none() {
        return format_pretty_json(data);
    }

    let mut out = String::new();
    if let Some(s) = stdout
        && !s.is_empty()
    {
        out.push_str(s);
        if !s.ends_with('\n') {
            out.push('\n');
        }
    }
    if let Some(s) = stderr
        && !s.is_empty()
    {
        out.push_str("[stderr]\n");
        out.push_str(s);
        if !s.ends_with('\n') {
            out.push('\n');
        }
    }
    out
}

fn format_docker_action(data: &Value) -> String {
    let Ok(resp) = serde_json::from_value::<DockerActionResponse>(data.clone()) else {
        return format_pretty_json(data);
    };
    format!(
        "Docker {} {} on {}: {}\n",
        resp.action, resp.container, resp.server_id, resp.status
    )
}

fn format_simple_ack(message: &str, data: &Value) -> String {
    if data.is_null() || data.as_object().is_some_and(|o| o.is_empty()) {
        return format!("{message}\n");
    }
    if let Some(ok) = data.get("ok").and_then(Value::as_bool)
        && ok
        && data.as_object().is_some_and(|o| o.len() == 1)
    {
        return format!("{message}\n");
    }
    format!("{message}\n{}", format_pretty_json(data))
}

fn render_table(headers: &[&str], rows: &[Vec<String>]) -> String {
    let mut widths: Vec<usize> = headers.iter().map(|h| h.len()).collect();
    for row in rows {
        for (i, cell) in row.iter().enumerate() {
            if let Some(w) = widths.get_mut(i) {
                *w = (*w).max(cell.chars().count());
            }
        }
    }

    let mut out = String::new();
    write_table_row(&mut out, headers, &widths);
    for row in rows {
        let cells: Vec<&str> = row.iter().map(String::as_str).collect();
        write_table_row(&mut out, &cells, &widths);
    }
    out
}

fn write_table_row(out: &mut String, cells: &[&str], widths: &[usize]) {
    let last_idx = cells.len().saturating_sub(1);
    for (i, cell) in cells.iter().enumerate() {
        if i > 0 {
            out.push_str("  ");
        }
        out.push_str(cell);
        if i < last_idx {
            let cell_len = cell.chars().count();
            if let Some(&width) = widths.get(i)
                && width > cell_len
            {
                for _ in 0..(width - cell_len) {
                    out.push(' ');
                }
            }
        }
    }
    out.push('\n');
}

fn format_bytes(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = KIB * 1024.0;
    const GIB: f64 = MIB * 1024.0;
    let b = bytes as f64;
    if b >= GIB {
        format!("{:.1} GiB", b / GIB)
    } else if b >= MIB {
        format!("{:.1} MiB", b / MIB)
    } else if b >= KIB {
        format!("{:.1} KiB", b / KIB)
    } else {
        format!("{bytes} B")
    }
}

fn format_duration_secs(seconds: u64) -> String {
    let days = seconds / 86_400;
    let hours = (seconds % 86_400) / 3_600;
    let mins = (seconds % 3_600) / 60;
    let secs = seconds % 60;
    if days > 0 {
        format!("{days}d {hours}h {mins}m")
    } else if hours > 0 {
        format!("{hours}h {mins}m {secs}s")
    } else if mins > 0 {
        format!("{mins}m {secs}s")
    } else {
        format!("{secs}s")
    }
}

fn percent_of(used: u64, total: u64) -> f64 {
    if total == 0 {
        0.0
    } else {
        (used as f64 / total as f64) * 100.0
    }
}
