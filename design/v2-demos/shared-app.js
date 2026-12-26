(function () {
  "use strict";

  const SERVERS = [
    {
      id: "prod-web-01",
      name: "prod-web-01",
      host: "198.51.100.11",
      port: 22,
      user: "deploy",
      group: "生产",
      favorite: true,
      status: "connected",
      os: "Ubuntu 24.04 LTS",
      uptime: "23天 4小时",
      connectedFor: "2h 14m",
      lastSeen: "已连接",
      cpu: 34,
      mem: 62,
      disk: 48,
      load: "0.42, 0.38, 0.41",
      cpuSeries: [28, 31, 30, 35, 39, 36, 33, 32, 37, 41, 38, 34, 35, 33, 34],
      memSeries: [59, 60, 60, 61, 61, 62, 62, 61, 62, 63, 62, 62, 62, 62, 62],
      cwd: "/etc/nginx/conf.d",
      files: [
        { name: "..", type: "dir", size: "-", perms: "drwxr-xr-x", mtime: "2026-12-20 09:12" },
        { name: "ssl", type: "dir", size: "4.0 KB", perms: "drwxr-x---", mtime: "2026-12-18 14:05" },
        { name: "harbor-api.conf", type: "file", lang: "nginx", size: "1.8 KB", perms: "-rw-r--r--", mtime: "2026-12-26 18:42" },
        { name: "docker-compose.yml", type: "file", lang: "yaml", size: "2.4 KB", perms: "-rw-r--r--", mtime: "2026-12-25 22:10" },
        { name: "reload-edge.sh", type: "file", lang: "bash", size: "612 B", perms: "-rwxr-xr-x", mtime: "2026-12-24 11:30" },
        { name: "upstream.toml", type: "file", lang: "toml", size: "940 B", perms: "-rw-r--r--", mtime: "2026-12-22 16:08" }
      ],
      containers: [
        { id: "c1", name: "nginx-gateway", image: "nginx:1.27-alpine", status: "running", uptime: "Up 3 days", ports: "80, 443 -> 443" },
        { id: "c2", name: "harbor-api", image: "ghcr.io/demo/api:v2.4", status: "running", uptime: "Up 18 hours", ports: "127.0.0.1:8080" },
        { id: "c3", name: "redis-session", image: "redis:7.4-alpine", status: "exited", uptime: "Exited (0) 12m ago", ports: "127.0.0.1:6379" },
        { id: "c4", name: "prom-exporter", image: "prom/node-exporter:v1.8", status: "running", uptime: "Up 23 days", ports: "9100/tcp" }
      ],
      processes: [
        { pid: 1842, user: "deploy", cpu: "14.2%", mem: "18.4%", cmd: "/usr/local/bin/harbor-api --workers 4" },
        { pid: 1024, user: "www-data", cpu: "6.8%", mem: "4.1%", cmd: "nginx: worker process" },
        { pid: 940, user: "root", cpu: "4.5%", mem: "12.9%", cmd: "/usr/bin/dockerd -H fd://" },
        { pid: 2219, user: "postgres", cpu: "3.1%", mem: "15.6%", cmd: "postgres: checkpointer" },
        { pid: 611, user: "root", cpu: "1.2%", mem: "2.3%", cmd: "/usr/lib/systemd/systemd-journald" }
      ]
    },
    {
      id: "prod-db-01",
      name: "prod-db-01",
      host: "198.51.100.12",
      port: 22,
      user: "ops",
      group: "生产",
      favorite: true,
      status: "connected",
      os: "Debian 12 Bookworm",
      uptime: "61天 11小时",
      connectedFor: "48m",
      lastSeen: "已连接",
      cpu: 18,
      mem: 74,
      disk: 66,
      load: "0.84, 0.79, 0.72",
      cpuSeries: [15, 17, 19, 16, 20, 22, 18, 17, 19, 18, 16, 17, 19, 18, 18],
      memSeries: [72, 73, 73, 73, 74, 74, 74, 74, 73, 74, 74, 74, 74, 74, 74],
      cwd: "/var/lib/postgresql/16",
      files: [
        { name: "..", type: "dir", size: "-", perms: "drwxr-xr-x", mtime: "2026-12-10 08:00" },
        { name: "postgresql.conf", type: "file", lang: "toml", size: "29.4 KB", perms: "-rw-r-----", mtime: "2026-12-19 20:15" },
        { name: "pg_hba.conf", type: "file", lang: "nginx", size: "4.7 KB", perms: "-rw-r-----", mtime: "2026-12-19 20:15" },
        { name: "backup-nightly.sh", type: "file", lang: "bash", size: "1.2 KB", perms: "-rwxr-x---", mtime: "2026-12-12 03:00" }
      ],
      containers: [
        { id: "db1", name: "postgres-primary", image: "postgres:16.4", status: "running", uptime: "Up 61 days", ports: "127.0.0.1:5432" },
        { id: "db2", name: "pgbouncer", image: "edoburu/pgbouncer:1.23", status: "running", uptime: "Up 61 days", ports: "6432/tcp" }
      ],
      processes: [
        { pid: 810, user: "postgres", cpu: "9.4%", mem: "48.2%", cmd: "postgres: walwriter & shared buffers" },
        { pid: 1122, user: "postgres", cpu: "4.1%", mem: "11.5%", cmd: "pgbouncer /etc/pgbouncer/pgbouncer.ini" },
        { pid: 412, user: "root", cpu: "1.1%", mem: "1.8%", cmd: "systemd-udevd" }
      ]
    },
    {
      id: "prod-edge-02",
      name: "prod-edge-02",
      host: "198.51.100.24",
      port: 2222,
      user: "deploy",
      group: "生产",
      favorite: false,
      status: "connected",
      os: "Ubuntu 24.04 LTS",
      uptime: "14天 9小时",
      connectedFor: "12m",
      lastSeen: "已连接",
      cpu: 11,
      mem: 38,
      disk: 29,
      load: "0.14, 0.19, 0.21",
      cpuSeries: [9, 10, 12, 11, 14, 13, 10, 11, 12, 11, 10, 11, 12, 11, 11],
      memSeries: [37, 37, 38, 38, 38, 38, 38, 38, 38, 38, 38, 38, 38, 38, 38],
      cwd: "/srv/caddy",
      files: [
        { name: "..", type: "dir", size: "-", perms: "drwxr-xr-x", mtime: "2026-12-01 10:00" },
        { name: "Caddyfile", type: "file", lang: "nginx", size: "1.1 KB", perms: "-rw-r--r--", mtime: "2026-12-23 19:20" },
        { name: "docker-compose.yml", type: "file", lang: "yaml", size: "1.4 KB", perms: "-rw-r--r--", mtime: "2026-12-23 19:22" }
      ],
      containers: [
        { id: "e1", name: "caddy-edge", image: "caddy:2.8-alpine", status: "running", uptime: "Up 14 days", ports: "80, 443" }
      ],
      processes: [
        { pid: 901, user: "caddy", cpu: "6.4%", mem: "14.0%", cmd: "caddy run --config /etc/caddy/Caddyfile" }
      ]
    },
    {
      id: "staging-api-01",
      name: "staging-api-01",
      host: "203.0.113.40",
      port: 22,
      user: "ubuntu",
      group: "测试",
      favorite: false,
      status: "offline",
      os: "Ubuntu 24.04 LTS",
      uptime: "-",
      connectedFor: "-",
      lastSeen: "3 小时前",
      cpu: 0,
      mem: 0,
      disk: 41,
      load: "-",
      cpuSeries: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
      memSeries: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
      cwd: "/home/ubuntu",
      files: [
        { name: "deploy.sh", type: "file", lang: "bash", size: "890 B", perms: "-rwxr-xr-x", mtime: "2026-12-20 15:10" }
      ],
      containers: [],
      processes: []
    },
    {
      id: "home-nas-01",
      name: "home-nas-01",
      host: "10.0.0.12",
      port: 22,
      user: "admin",
      group: "个人",
      favorite: false,
      status: "unconfigured",
      os: "Debian 12",
      uptime: "-",
      connectedFor: "-",
      lastSeen: "凭据待配置",
      cpu: 0,
      mem: 0,
      disk: 0,
      load: "-",
      cpuSeries: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
      memSeries: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
      cwd: "/home/admin",
      files: [],
      containers: [],
      processes: []
    }
  ];

  const FILE_CONTENTS = {
    "harbor-api.conf": `# 合成演示配置 — Nginx Upstream\nserver {\n    listen 443 ssl http2;\n    server_name api.demo.example.com;\n\n    ssl_certificate     /etc/nginx/conf.d/ssl/fullchain.pem;\n    ssl_certificate_key /etc/nginx/conf.d/ssl/privkey.pem;\n\n    location / {\n        proxy_pass http://127.0.0.1:8080;\n        proxy_set_header Host $host;\n        proxy_set_header X-Forwarded-Proto $scheme;\n        proxy_read_timeout 60s;\n    }\n}\n`,
    "docker-compose.yml": `# 合成演示配置\nservices:\n  harbor-api:\n    image: ghcr.io/demo/api:v2.4\n    restart: unless-stopped\n    ports:\n      - "127.0.0.1:8080:8080"\n    environment:\n      RUST_LOG: info\n\n  redis-session:\n    image: redis:7.4-alpine\n    restart: unless-stopped\n    command: ["redis-server", "--appendonly", "yes"]\n`,
    "reload-edge.sh": `#!/usr/bin/env bash\nset -euo pipefail\n\necho "[info] testing nginx config..."\nsudo nginx -t\nsudo systemctl reload nginx\necho "[ok] nginx reloaded cleanly"\n`,
    "upstream.toml": `[pool]\nmax_connections = 128\nidle_timeout_secs = 300\n\n[healthcheck]\npath = "/healthz"\ninterval_secs = 15\n`,
    "postgresql.conf": `# 合成演示配置\nmax_connections = 200\nshared_buffers = 4GB\neffective_cache_size = 12GB\nwork_mem = 16MB\nwal_level = replica\n`,
    "pg_hba.conf": `# TYPE  DATABASE  USER  ADDRESS        METHOD\nlocal   all       all                  peer\nhost    all       all   127.0.0.1/32   scram-sha-256\n`,
    "Caddyfile": `demo.example.com {\n    reverse_proxy 127.0.0.1:8080\n    encode zstd gzip\n}\n`
  };

  const AGENT_SCENARIO = [
    { type: "meta", text: "harbor-cli · Claude Code 经本地 IPC 接入会话 [session:agent-01]" },
    { type: "cmd", text: "docker ps -a --format 'table {{.Names}}\\t{{.Status}}'" },
    { type: "out", text: "NAMES            STATUS" },
    { type: "out", text: "nginx-gateway    Up 3 days" },
    { type: "out", text: "harbor-api       Up 18 hours" },
    { type: "warn", text: "redis-session    Exited (0) 12 minutes ago" },
    { type: "cmd", text: "docker logs --tail 4 redis-session" },
    { type: "dim", text: "1:M 26 Dec 2026 22:38:11.012 * User requested shutdown..." },
    { type: "dim", text: "1:M 26 Dec 2026 22:38:11.019 * Saving the final RDB snapshot before exiting." },
    { type: "dim", text: "1:M 26 Dec 2026 22:38:11.064 # Redis is now ready to exit, bye bye..." },
    { type: "cmd", text: "docker start redis-session && docker exec redis-session redis-cli ping" },
    { type: "ok", text: "redis-session" },
    { type: "ok", text: "PONG" },
    { type: "meta", text: "harbor term read 已返回屏幕快照 · 等待下一步指令（随时可直接接管）" }
  ];

  const state = {
    serverId: "prod-web-01",
    search: "",
    activeTab: "terminal",
    splitOpen: true,
    splitView: "files",
    splitRatio: 0.58,
    activeSession: "agent-01",
    sessionsByServer: {},
    cliEnabled: true,
    agentRunning: false,
    agentTookOver: false,
    agentStepIndex: 0,
    agentTimer: null,
    editingFile: null,
    editingContent: "",
    editingDirty: false,
    dockerLogContainer: null,
    paletteOpen: false,
    paletteQuery: "",
    themeMode: document.documentElement.dataset.defaultTheme || "light",
    terminalLight: false,
    toast: null,
    toastTimer: null
  };

  function initSessions() {
    SERVERS.forEach((srv) => {
      state.sessionsByServer[srv.id] = [
        {
          id: "zsh-1",
          title: "zsh #1",
          isAgent: false,
          lines: [
            { type: "cmd", prompt: `${srv.user}@${srv.name}:~$`, text: "uptime" },
            { type: "out", text: ` 22:51:04 up ${srv.uptime},  1 user,  load average: ${srv.load}` },
            { type: "cmd", prompt: `${srv.user}@${srv.name}:~$`, text: "systemctl status nginx --no-pager | head -n 4" },
            { type: "ok", text: "● nginx.service - A high performance web server and reverse proxy" },
            { type: "out", text: "   Loaded: loaded (/lib/systemd/system/nginx.service; enabled)" },
            { type: "ok", text: "   Active: active (running) since Mon 2026-12-23 18:10:02 CST" }
          ]
        },
        {
          id: "agent-01",
          title: "AI · Claude Code",
          isAgent: true,
          agentName: "Claude Code",
          lines: [
            { type: "meta", text: "harbor-cli 已附加到此独立终端 · 点击右上角「模拟 AI 执行」可实时观看流式操作" },
            { type: "cmd", prompt: `${srv.user}@${srv.name}:~$`, text: "uname -srm && df -h / | tail -n 1" },
            { type: "out", text: "Linux 6.8.0-49-generic x86_64" },
            { type: "out", text: "/dev/vda1        80G   38G   39G  48% /" }
          ]
        }
      ];
    });
  }

  function currentServer() {
    return SERVERS.find((s) => s.id === state.serverId) || SERVERS[0];
  }

  function currentSessions() {
    return state.sessionsByServer[state.serverId] || [];
  }

  function activeSessionObj() {
    const list = currentSessions();
    return list.find((s) => s.id === state.activeSession) || list[0];
  }

  function showToast(msg) {
    state.toast = msg;
    renderToast();
    clearTimeout(state.toastTimer);
    state.toastTimer = setTimeout(() => {
      state.toast = null;
      renderToast();
    }, 2600);
  }

  function escapeHtml(str) {
    return String(str)
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;")
      .replace(/"/g, "&quot;");
  }

  function highlightCode(text) {
    return escapeHtml(text)
      .split("\n")
      .map((line) => {
        if (/^\s*#/.test(line)) return `<span class="tok-comment">${line}</span>`;
        return line
          .replace(/\b(server|location|listen|proxy_pass|services|image|restart|ports|environment|set|echo|sudo)\b/g, '<span class="tok-kw">$1</span>')
          .replace(/(".*?")/g, '<span class="tok-str">$1</span>')
          .replace(/\b(\d+(?:s|GB|MB|KB)?)\b/g, '<span class="tok-num">$1</span>');
      })
      .join("\n");
  }

  function buildSparkline(values, colorVar) {
    const w = 260;
    const h = 68;
    const pad = 6;
    const pts = values.map((v, i) => {
      const x = pad + (i / (values.length - 1)) * (w - pad * 2);
      const y = h - pad - (Math.max(0, Math.min(100, v)) / 100) * (h - pad * 2);
      return [x.toFixed(1), y.toFixed(1)];
    });
    const linePath = pts.map((p, i) => `${i === 0 ? "M" : "L"}${p[0]},${p[1]}`).join(" ");
    const areaPath = `${linePath} L${w - pad},${h - pad} L${pad},${h - pad} Z`;
    return `
      <svg class="spark-svg" viewBox="0 0 ${w} ${h}" preserveAspectRatio="none">
        <line x1="${pad}" y1="${h / 2}" x2="${w - pad}" y2="${h / 2}" class="spark-grid" />
        <path d="${areaPath}" class="spark-area" style="fill:${colorVar}" />
        <path d="${linePath}" class="spark-line" style="stroke:${colorVar}" />
      </svg>
    `;
  }

  function stopAgentStream(reason) {
    if (state.agentTimer) {
      clearInterval(state.agentTimer);
      state.agentTimer = null;
    }
    const wasRunning = state.agentRunning;
    state.agentRunning = false;
    if (wasRunning && reason) {
      const sess = currentSessions().find((s) => s.isAgent);
      if (sess) {
        sess.lines.push({ type: "warn", text: reason });
      }
    }
    render();
  }

  function startAgentSimulation() {
    if (!state.cliEnabled) {
      showToast("本地 CLI 控制已关闭，请先在底部状态栏开启");
      return;
    }
    const srv = currentServer();
    if (srv.status !== "connected") {
      showToast(`服务器 ${srv.name} 当前未连接`);
      return;
    }
    stopAgentStream();
    state.activeTab = "terminal";
    state.activeSession = "agent-01";
    state.agentRunning = true;
    state.agentTookOver = false;
    state.agentStepIndex = 0;

    const sess = currentSessions().find((s) => s.id === "agent-01");
    sess.lines.push({ type: "meta", text: "─── 新一轮 AI Agent 操作开始（可随时按 Ctrl+C 或直接输入接管）───" });
    render();

    state.agentTimer = setInterval(() => {
      if (!state.cliEnabled || !state.agentRunning) {
        stopAgentStream();
        return;
      }
      const step = AGENT_SCENARIO[state.agentStepIndex];
      if (!step) {
        clearInterval(state.agentTimer);
        state.agentTimer = null;
        state.agentRunning = false;
        // Also mark redis-session running to show live cross-panel state!
        const redis = srv.containers.find((c) => c.name === "redis-session");
        if (redis) {
          redis.status = "running";
          redis.uptime = "Up 2 seconds";
        }
        showToast("AI Agent 已完成操作（redis-session 已恢复运行）");
        render();
        return;
      }
      if (step.type === "cmd") {
        sess.lines.push({ type: "cmd", prompt: `${srv.user}@${srv.name}:~$`, text: step.text });
      } else {
        sess.lines.push(step);
      }
      state.agentStepIndex += 1;
      renderTerminalBody();
      renderTopAndStatus();
    }, 620);
  }

  function interruptAgent(manualCmd) {
    if (state.agentRunning) {
      state.agentTookOver = true;
      stopAgentStream("^C [已由人工接管 · CLI 控制权已让出，键盘完全自由]");
      showToast("已中断 AI Agent 并接管当前终端");
    }
    if (manualCmd) {
      const srv = currentServer();
      const sess = activeSessionObj();
      sess.lines.push({ type: "cmd", prompt: `${srv.user}@${srv.name}:~$`, text: manualCmd });
      if (manualCmd === "clear") {
        sess.lines = [{ type: "meta", text: "终端已清屏" }];
      } else if (manualCmd.startsWith("ls")) {
        sess.lines.push({ type: "out", text: srv.files.map((f) => f.name).join("  ") || "(empty)" });
      } else {
        sess.lines.push({ type: "out", text: `[demo] 已在 ${srv.name} 执行: ${manualCmd}` });
      }
      renderTerminalBody();
    }
  }

  function renderDemoSwitcher() {
    const currentDemo = document.documentElement.dataset.demoId || "01";
    const supportsDual = document.documentElement.dataset.supportsDual === "true";
    const supportsTermLight = document.documentElement.dataset.supportsTermLight === "true";
    const host = document.getElementById("demo-ribbon");
    if (!host) return;
    host.innerHTML = `
      <div class="demo-ribbon-left">
        <a href="./index.html" class="demo-pill">← 对比总览</a>
        <span class="demo-sep"></span>
        <a href="./01-apple-clarity.html" class="demo-pill ${currentDemo === "01" ? "is-current" : ""}">01 苹果原生浅灰白</a>
        <a href="./02-warm-paper.html" class="demo-pill ${currentDemo === "02" ? "is-current" : ""}">02 暖纸极简</a>
        <a href="./03-modern-dark.html" class="demo-pill ${currentDemo === "03" ? "is-current" : ""}">03 现代暗色对照</a>
      </div>
      <div class="demo-ribbon-right">
        <span class="demo-tag">合成演示数据 · GPUI 原型</span>
        ${supportsDual ? `<button class="demo-pill" data-action="toggle-theme">${state.themeMode === "dark" ? "☀ 切回浅色" : "☾ 预览暗色态"}</button>` : ""}
        ${supportsTermLight ? `<button class="demo-pill" data-action="toggle-term-light">${state.terminalLight ? "深色终端" : "护眼浅色终端"}</button>` : ""}
      </div>
    `;
  }

  function renderSidebar() {
    const el = document.getElementById("sidebar");
    if (!el) return;
    const q = state.search.trim().toLowerCase();
    const filtered = SERVERS.filter((s) =>
      !q || s.name.toLowerCase().includes(q) || s.host.includes(q) || s.group.includes(q)
    );
    const favs = filtered.filter((s) => s.favorite);
    const groups = ["生产", "测试", "个人"];

    const renderRow = (srv) => {
      const active = srv.id === state.serverId;
      const dotClass =
        srv.status === "connected" ? "dot-ok" : srv.status === "offline" ? "dot-off" : "dot-warn";
      const hasAgent = srv.id === "prod-web-01" && state.agentRunning;
      const fact =
        srv.status === "connected"
          ? `CPU ${srv.cpu}%`
          : srv.status === "offline"
          ? "离线"
          : "待配凭据";
      return `
        <button class="srv-row ${active ? "is-active" : ""}" data-action="select-server" data-server-id="${srv.id}">
          <span class="srv-dot ${dotClass}"></span>
          <span class="srv-meta">
            <span class="srv-name-line">
              <span class="srv-name">${escapeHtml(srv.name)}</span>
              ${hasAgent ? '<span class="agent-mini-pill">AI</span>' : ""}
            </span>
            <span class="srv-host">${escapeHtml(srv.user)}@${escapeHtml(srv.host)}</span>
          </span>
          <span class="srv-fact">${escapeHtml(fact)}</span>
        </button>
      `;
    };

    let listHtml = "";
    if (favs.length > 0 && !q) {
      listHtml += `<div class="nav-group-label">置顶收藏 <span>${favs.length}</span></div>`;
      listHtml += favs.map(renderRow).join("");
    }
    groups.forEach((g) => {
      const items = filtered.filter((s) => s.group === g && (!s.favorite || q));
      if (!items.length) return;
      listHtml += `<div class="nav-group-label">${g} <span>${items.length}</span></div>`;
      listHtml += items.map(renderRow).join("");
    });

    el.innerHTML = `
      <div class="sidebar-header">
        <div class="window-controls" aria-hidden="true">
          <span class="wc wc-close"></span><span class="wc wc-min"></span><span class="wc wc-max"></span>
        </div>
        <div class="brand-lockup">
          <span class="brand-mark">H</span>
          <span class="brand-name">Harbor</span>
          <span class="brand-badge">GPUI</span>
        </div>
      </div>
      <div class="sidebar-search-wrap">
        <div class="search-box">
          <span class="search-icon">⌕</span>
          <input id="sidebar-search-input" type="text" placeholder="搜索服务器或 IP…" value="${escapeHtml(state.search)}" />
          <button class="kbd-btn" data-action="open-palette" title="打开命令面板">⌘K</button>
        </div>
      </div>
      <div class="sidebar-list">${listHtml || '<div class="empty-hint">未找到匹配服务器</div>'}</div>
      <div class="sidebar-footer">
        <button class="btn-secondary btn-sm" data-action="toast" data-msg="新建服务器表单（仅将凭据写入系统 Keychain）">+ 添加服务器</button>
        <button class="btn-ghost btn-sm" data-action="toast" data-msg="从 ~/.ssh/config 安全预览导入（凭据待配置）">导入 SSH</button>
      </div>
    `;
  }

  function renderTopAndStatus() {
    const srv = currentServer();
    const topEl = document.getElementById("workspace-topbar");
    if (topEl) {
      const statusText =
        srv.status === "connected"
          ? `已连接 · ${srv.connectedFor}`
          : srv.status === "offline"
          ? "已断开 · 点击重连"
          : "凭据待配置";
      const statusCls =
        srv.status === "connected" ? "badge-ok" : srv.status === "offline" ? "badge-off" : "badge-warn";

      topEl.innerHTML = `
        <div class="topbar-left">
          <div class="topbar-title-row">
            <h1 class="ws-title">${escapeHtml(srv.name)}</h1>
            <span class="status-pill ${statusCls}"><i class="pill-dot"></i>${statusText}</span>
            ${state.agentRunning ? '<span class="status-pill badge-agent"><i class="pill-dot pulse"></i>AI Agent 正在操作终端</span>' : ""}
          </div>
          <div class="ws-subtitle">${escapeHtml(srv.user)}@${escapeHtml(srv.host)}:${srv.port} · ${escapeHtml(srv.os)} · 运行 ${escapeHtml(srv.uptime)}</div>
        </div>
        <div class="topbar-metrics">
          <div class="mini-metric">
            <div class="mm-head"><span>CPU</span><b>${srv.cpu}%</b></div>
            <div class="mm-bar"><i style="width:${srv.cpu}%"></i></div>
          </div>
          <div class="mini-metric">
            <div class="mm-head"><span>内存</span><b>${srv.mem}%</b></div>
            <div class="mm-bar"><i style="width:${srv.mem}%"></i></div>
          </div>
          <div class="mini-metric">
            <div class="mm-head"><span>磁盘</span><b>${srv.disk}%</b></div>
            <div class="mm-bar"><i style="width:${srv.disk}%"></i></div>
          </div>
        </div>
        <div class="topbar-actions">
          <button class="btn-secondary btn-sm ${state.splitOpen ? "is-toggled" : ""}" data-action="toggle-split" title="切换同服务器分屏">
            ${state.splitOpen ? "◧ 分屏已开" : "◧ 开启分屏"}
          </button>
          <button class="btn-primary btn-sm" data-action="run-agent">
            ${state.agentRunning ? "● AI 执行中…" : "▶ 模拟 AI 执行"}
          </button>
        </div>
      `;
    }

    const tabsEl = document.getElementById("workspace-tabs");
    if (tabsEl) {
      const tabs = [
        { id: "terminal", label: "终端", count: currentSessions().length },
        { id: "files", label: "SFTP 文件", count: srv.files.length },
        { id: "monitor", label: "系统监控" },
        { id: "docker", label: "Docker", count: srv.containers.length }
      ];
      tabsEl.innerHTML = `
        <div class="tab-group">
          ${tabs
            .map(
              (t) => `
            <button class="ws-tab ${state.activeTab === t.id ? "is-active" : ""}" data-action="select-tab" data-tab="${t.id}">
              <span>${t.label}</span>
              ${typeof t.count === "number" ? `<span class="tab-count">${t.count}</span>` : ""}
            </button>
          `
            )
            .join("")}
        </div>
        ${
          state.splitOpen
            ? `<div class="split-selector">
                <span class="split-label">右侧分屏：</span>
                ${["files", "monitor", "docker"]
                  .map((v) => {
                    const names = { files: "文件", monitor: "监控", docker: "Docker" };
                    return `<button class="split-chip ${state.splitView === v ? "is-active" : ""}" data-action="select-split" data-split="${v}">${names[v]}</button>`;
                  })
                  .join("")}
              </div>`
            : ""
        }
      `;
    }

    const statusEl = document.getElementById("status-bar");
    if (statusEl) {
      statusEl.innerHTML = `
        <div class="sb-left">
          <span class="sb-item"><i class="sb-dot ${srv.status === "connected" ? "ok" : "off"}"></i>SSH 多路复用 · 保活 3 台</span>
          <span class="sb-sep"></span>
          <span class="sb-item">路径：<code>${escapeHtml(srv.cwd)}</code></span>
        </div>
        <div class="sb-right">
          <span class="sb-item cli-ipc-info">
            <i class="sb-dot ${state.cliEnabled ? (state.agentRunning ? "agent" : "ok") : "off"}"></i>
            本机 CLI 控制面（${state.cliEnabled ? "UDS/Pipe 就绪 · 1 个 Agent 会话" : "已关闭"}）
          </span>
          <label class="cli-switch" title="允许本机外部 AI Agent 经 harbor CLI 接入">
            <input type="checkbox" ${state.cliEnabled ? "checked" : ""} data-action="toggle-cli" />
            <span class="cli-switch-track"></span>
          </label>
          <button class="btn-danger-ghost btn-xs" data-action="kill-cli" ${!state.cliEnabled && !state.agentRunning ? "disabled" : ""}>一键熔断</button>
        </div>
      `;
    }
  }

  function renderTerminalPane() {
    const srv = currentServer();
    if (srv.status !== "connected") {
      return `
        <div class="empty-state-box">
          <div class="empty-title">${srv.status === "offline" ? "服务器未连接" : "凭据待配置"}</div>
          <div class="empty-desc">${
            srv.status === "offline"
              ? `尚未与 ${srv.host} 建立 SSH 会话，连接后自动恢复终端。`
              : "该服务器从 SSH Config 导入，请先在系统 Keychain 补充密码或私钥后再连接。"
          }</div>
          <button class="btn-primary btn-sm" data-action="connect-server">立即连接 ${escapeHtml(srv.name)}</button>
        </div>
      `;
    }
    const sessions = currentSessions();
    const sess = activeSessionObj();
    return `
      <div class="term-shell ${state.terminalLight ? "is-light-term" : ""}">
        <div class="term-tabbar">
          <div class="term-tabs">
            ${sessions
              .map(
                (s) => `
              <button class="term-tab ${s.id === sess.id ? "is-active" : ""} ${s.isAgent ? "is-agent-tab" : ""}" data-action="select-session" data-session="${s.id}">
                ${s.isAgent ? `<span class="agent-dot ${state.agentRunning ? "pulse" : ""}"></span>` : '<span class="term-icon">&gt;_</span>'}
                <span>${escapeHtml(s.title)}</span>
              </button>
            `
              )
              .join("")}
            <button class="term-add-btn" data-action="new-session" title="新建 SSH 终端会话（最多 8 个）">+</button>
          </div>
          <div class="term-tools">
            ${
              sess.isAgent
                ? `<span class="agent-hint-text">${
                    state.agentRunning
                      ? "Agent 实时输出中 · 键盘未锁定"
                      : state.agentTookOver
                      ? "已由你接管"
                      : "独立 Agent 会话"
                  }</span>
                  ${
                    state.agentRunning
                      ? '<button class="btn-danger-soft btn-xs" data-action="interrupt-agent">Ctrl+C 接管中断</button>'
                      : '<button class="btn-secondary btn-xs" data-action="run-agent">▶ 重放 AI 操作</button>'
                  }`
                : '<span class="agent-hint-text">alacritty_terminal · 120fps GPUI</span>'
            }
          </div>
        </div>
        <div class="term-body" id="term-scroll-body">
          ${renderTermLinesHtml(sess)}
        </div>
        <form class="term-input-bar" id="term-input-form">
          <span class="term-input-prompt">${escapeHtml(srv.user)}@${escapeHtml(srv.name)}:~$</span>
          <input id="term-cmd-input" type="text" autocomplete="off" placeholder="${
            state.agentRunning ? "直接输入命令并回车即可无缝接管 Agent 终端…" : "输入命令回车体验交互（试试 ls、clear）…"
          }" />
          <span class="term-shortcut-hint">Ctrl+C 中断</span>
        </form>
      </div>
    `;
  }

  function renderTermLinesHtml(sess) {
    return sess.lines
      .map((line) => {
        if (line.type === "cmd") {
          return `<div class="t-line"><span class="t-prompt">${escapeHtml(line.prompt)}</span> <span class="t-cmd">${escapeHtml(line.text)}</span></div>`;
        }
        if (line.type === "meta") {
          return `<div class="t-line t-meta">${escapeHtml(line.text)}</div>`;
        }
        if (line.type === "ok") {
          return `<div class="t-line t-ok">${escapeHtml(line.text)}</div>`;
        }
        if (line.type === "warn") {
          return `<div class="t-line t-warn">${escapeHtml(line.text)}</div>`;
        }
        if (line.type === "dim") {
          return `<div class="t-line t-dim">${escapeHtml(line.text)}</div>`;
        }
        return `<div class="t-line">${escapeHtml(line.text)}</div>`;
      })
      .join("") + `<div class="t-line"><span class="t-cursor"></span></div>`;
  }

  function renderTerminalBody() {
    const body = document.getElementById("term-scroll-body");
    if (!body) return;
    body.innerHTML = renderTermLinesHtml(activeSessionObj());
    body.scrollTop = body.scrollHeight;
  }

  function renderFilesPane(compact) {
    const srv = currentServer();
    if (state.editingFile) {
      return `
        <div class="pane-card editor-card">
          <div class="pane-toolbar">
            <div class="pane-title-group">
              <button class="btn-ghost btn-xs" data-action="close-editor">← 返回目录</button>
              <span class="editor-filename">${escapeHtml(srv.cwd)}/${escapeHtml(state.editingFile.name)}</span>
              <span class="lang-tag">${escapeHtml(state.editingFile.lang || "text")} · Tree-sitter</span>
              ${state.editingDirty ? '<span class="dirty-dot">● 未保存</span>' : ""}
            </div>
            <div class="pane-actions">
              <button class="btn-primary btn-xs" data-action="save-editor">保存至远端 ⌘S</button>
            </div>
          </div>
          <div class="code-editor-wrap">
            <div class="code-preview-layer" aria-hidden="true">${highlightCode(state.editingContent)}</div>
            <textarea id="code-editor-textarea" class="code-textarea" spellcheck="false">${escapeHtml(state.editingContent)}</textarea>
          </div>
        </div>
      `;
    }
    return `
      <div class="pane-card">
        <div class="pane-toolbar">
          <div class="breadcrumb">
            <span class="bc-root">SFTP</span>
            <span class="bc-sep">/</span>
            <span class="bc-path">${escapeHtml(srv.cwd)}</span>
          </div>
          <div class="pane-actions">
            <button class="btn-ghost btn-xs" data-action="toast" data-msg="新建远端目录（经 RemotePath::try_new 校验）">新建文件夹</button>
            <button class="btn-secondary btn-xs" data-action="toast" data-msg="上传文件（原子无覆盖提交）">上传</button>
          </div>
        </div>
        <div class="table-wrap">
          <table class="data-table ${compact ? "is-compact" : ""}">
            <thead>
              <tr><th>名称</th><th>大小</th>${compact ? "" : "<th>权限</th><th>修改时间</th>"}<th class="col-act">操作</th></tr>
            </thead>
            <tbody>
              ${
                srv.files.length
                  ? srv.files
                      .map(
                        (f) => `
                  <tr>
                    <td>
                      <button class="file-link" data-action="${f.type === "file" ? "open-file" : "toast"}" data-file="${escapeHtml(f.name)}" data-msg="浏览目录 ${escapeHtml(f.name)}">
                        <span class="f-icon">${f.type === "dir" ? "▸" : "◦"}</span>
                        <span>${escapeHtml(f.name)}</span>
                      </button>
                    </td>
                    <td class="mono muted">${escapeHtml(f.size)}</td>
                    ${compact ? "" : `<td class="mono muted">${escapeHtml(f.perms)}</td><td class="mono muted">${escapeHtml(f.mtime)}</td>`}
                    <td class="col-act">
                      ${
                        f.type === "file"
                          ? `<button class="btn-ghost btn-xs" data-action="open-file" data-file="${escapeHtml(f.name)}">编辑</button>`
                          : `<span class="muted text-xs">目录</span>`
                      }
                    </td>
                  </tr>
                `
                      )
                      .join("")
                  : '<tr><td colspan="5" class="empty-cell">暂无文件（请先连接服务器）</td></tr>'
              }
            </tbody>
          </table>
        </div>
      </div>
    `;
  }

  function renderMonitorPane(compact) {
    const srv = currentServer();
    return `
      <div class="pane-card monitor-card">
        <div class="pane-toolbar">
          <div class="pane-title-group">
            <span class="pane-heading">系统监控</span>
            <span class="muted text-xs">近 5 分钟内存采样 · 2s 间隔</span>
          </div>
          <span class="mono text-xs muted">Load: ${escapeHtml(srv.load)}</span>
        </div>
        <div class="kpi-grid ${compact ? "is-compact" : ""}">
          <div class="kpi-box">
            <div class="kpi-label">CPU 使用率</div>
            <div class="kpi-val">${srv.cpu}%</div>
            ${buildSparkline(srv.cpuSeries, "var(--accent)")}
          </div>
          <div class="kpi-box">
            <div class="kpi-label">内存占用</div>
            <div class="kpi-val">${srv.mem}%</div>
            ${buildSparkline(srv.memSeries, "var(--ok)")}
          </div>
          <div class="kpi-box">
            <div class="kpi-label">根分区磁盘</div>
            <div class="kpi-val">${srv.disk}%</div>
            <div class="disk-meter"><i style="width:${srv.disk}%"></i></div>
            <div class="kpi-sub">38.4 GB / 80.0 GB</div>
          </div>
        </div>
        <div class="sub-heading">Top 进程</div>
        <div class="table-wrap">
          <table class="data-table is-compact">
            <thead><tr><th>PID</th><th>CPU</th><th>内存</th><th>命令</th></tr></thead>
            <tbody>
              ${
                srv.processes.length
                  ? srv.processes
                      .map(
                        (p) => `
                  <tr>
                    <td class="mono muted">${p.pid}</td>
                    <td class="mono">${p.cpu}</td>
                    <td class="mono muted">${p.mem}</td>
                    <td class="mono truncate">${escapeHtml(p.cmd)}</td>
                  </tr>
                `
                      )
                      .join("")
                  : '<tr><td colspan="4" class="empty-cell">无活跃采样</td></tr>'
              }
            </tbody>
          </table>
        </div>
      </div>
    `;
  }

  function renderDockerPane(compact) {
    const srv = currentServer();
    return `
      <div class="pane-card">
        <div class="pane-toolbar">
          <div class="pane-title-group">
            <span class="pane-heading">Docker 容器</span>
            <span class="muted text-xs">${srv.containers.length} 个容器</span>
          </div>
          <button class="btn-ghost btn-xs" data-action="toast" data-msg="已刷新容器列表">刷新</button>
        </div>
        <div class="table-wrap">
          <table class="data-table ${compact ? "is-compact" : ""}">
            <thead><tr><th>容器</th><th>状态</th>${compact ? "" : "<th>镜像</th>"}<th class="col-act">操作</th></tr></thead>
            <tbody>
              ${
                srv.containers.length
                  ? srv.containers
                      .map(
                        (c) => `
                  <tr>
                    <td>
                      <div class="c-name">${escapeHtml(c.name)}</div>
                      <div class="mono muted text-xs">${escapeHtml(c.ports)}</div>
                    </td>
                    <td>
                      <span class="c-status ${c.status === "running" ? "is-up" : "is-down"}">
                        <i></i>${c.status === "running" ? "运行中" : "已停止"}
                      </span>
                      <div class="mono muted text-xs">${escapeHtml(c.uptime)}</div>
                    </td>
                    ${compact ? "" : `<td class="mono muted text-xs">${escapeHtml(c.image)}</td>`}
                    <td class="col-act">
                      <div class="row-btns">
                        <button class="btn-ghost btn-xs" data-action="docker-toggle" data-cid="${c.id}">${c.status === "running" ? "重启" : "启动"}</button>
                        <button class="btn-ghost btn-xs" data-action="docker-exec" data-cname="${escapeHtml(c.name)}">Exec</button>
                      </div>
                    </td>
                  </tr>
                `
                      )
                      .join("")
                  : '<tr><td colspan="4" class="empty-cell">未检测到容器</td></tr>'
              }
            </tbody>
          </table>
        </div>
      </div>
    `;
  }

  function renderViewById(viewId, compact) {
    if (viewId === "terminal") return renderTerminalPane();
    if (viewId === "files") return renderFilesPane(compact);
    if (viewId === "monitor") return renderMonitorPane(compact);
    if (viewId === "docker") return renderDockerPane(compact);
    return "";
  }

  function renderWorkspaceBody() {
    const bodyEl = document.getElementById("workspace-body");
    if (!bodyEl) return;
    const showSplit = state.splitOpen && state.activeTab === "terminal";
    if (!showSplit) {
      bodyEl.innerHTML = `<div class="single-pane">${renderViewById(state.activeTab, false)}</div>`;
    } else {
      const leftPct = (state.splitRatio * 100).toFixed(2);
      const rightPct = ((1 - state.splitRatio) * 100).toFixed(2);
      bodyEl.innerHTML = `
        <div class="split-layout">
          <div class="split-primary" style="width:${leftPct}%">${renderViewById("terminal", false)}</div>
          <div class="split-resizer" id="split-resizer" title="拖拽调整分屏比例"><span></span></div>
          <div class="split-secondary" style="width:${rightPct}%">${renderViewById(state.splitView, true)}</div>
        </div>
      `;
    }
    const termScroll = document.getElementById("term-scroll-body");
    if (termScroll) termScroll.scrollTop = termScroll.scrollHeight;
  }

  function renderPalette() {
    const host = document.getElementById("command-palette-host");
    if (!host) return;
    if (!state.paletteOpen) {
      host.innerHTML = "";
      return;
    }
    const q = state.paletteQuery.trim().toLowerCase();
    const items = [
      ...SERVERS.map((s) => ({
        group: "切换服务器",
        label: `${s.name}  (${s.host})`,
        hint: s.group,
        action: "select-server",
        val: s.id
      })),
      { group: "快捷操作", label: "模拟 AI Agent 实时执行终端命令", hint: "harbor-cli", action: "run-agent" },
      { group: "快捷操作", label: "切换同服务器分屏（终端 + 文件/监控）", hint: "Split", action: "toggle-split" },
      { group: "快捷操作", label: "打开 SFTP 文件管理", hint: "Tab", action: "select-tab", val: "files" },
      { group: "快捷操作", label: "打开 Docker 容器管理", hint: "Tab", action: "select-tab", val: "docker" }
    ].filter((it) => !q || it.label.toLowerCase().includes(q) || it.group.includes(q));

    host.innerHTML = `
      <div class="modal-backdrop" data-action="close-palette">
        <div class="palette-box" onclick="event.stopPropagation()">
          <div class="palette-input-row">
            <span class="search-icon">⌘</span>
            <input id="palette-input" type="text" placeholder="搜索服务器、切换分屏或执行命令…" value="${escapeHtml(state.paletteQuery)}" />
            <kbd>ESC</kbd>
          </div>
          <div class="palette-list">
            ${items
              .map(
                (it) => `
              <button class="palette-item" data-palette-action="${it.action}" data-palette-val="${escapeHtml(it.val || "")}">
                <span><small class="p-grp">${it.group}</small> ${escapeHtml(it.label)}</span>
                <span class="p-hint">${escapeHtml(it.hint)}</span>
              </button>
            `
              )
              .join("")}
          </div>
        </div>
      </div>
    `;
    const inp = document.getElementById("palette-input");
    if (inp) {
      inp.focus();
      inp.setSelectionRange(inp.value.length, inp.value.length);
    }
  }

  function renderToast() {
    const el = document.getElementById("toast-host");
    if (!el) return;
    el.innerHTML = state.toast ? `<div class="toast-pill">${escapeHtml(state.toast)}</div>` : "";
  }

  function applyThemeAttrs() {
    document.documentElement.dataset.theme = state.themeMode;
  }

  function render() {
    applyThemeAttrs();
    renderDemoSwitcher();
    renderSidebar();
    renderTopAndStatus();
    renderWorkspaceBody();
    renderPalette();
    renderToast();
  }

  function bindGlobalEvents() {
    document.addEventListener("click", (e) => {
      const btn = e.target.closest("[data-action]");
      if (btn) {
        const act = btn.dataset.action;
        if (act === "select-server") {
          const prev = state.serverId;
          state.serverId = btn.dataset.serverId;
          state.editingFile = null;
          if (prev !== state.serverId) {
            const sessions = currentSessions();
            state.activeSession = sessions[0] ? sessions[0].id : "zsh-1";
            showToast(`已切换至 ${currentServer().name}（原服务器终端会话后台保活）`);
          }
          render();
        } else if (act === "select-tab") {
          state.activeTab = btn.dataset.tab;
          render();
        } else if (act === "select-split") {
          state.splitView = btn.dataset.split;
          state.splitOpen = true;
          state.activeTab = "terminal";
          render();
        } else if (act === "toggle-split") {
          state.splitOpen = !state.splitOpen;
          if (state.splitOpen) state.activeTab = "terminal";
          render();
        } else if (act === "select-session") {
          state.activeSession = btn.dataset.session;
          render();
        } else if (act === "new-session") {
          const list = currentSessions();
          if (list.length >= 8) {
            showToast("单台服务器最多支持 8 个并发终端会话");
            return;
          }
          const idx = list.filter((s) => !s.isAgent).length + 1;
          const id = `zsh-${Date.now()}`;
          const srv = currentServer();
          list.push({
            id,
            title: `zsh #${idx}`,
            isAgent: false,
            lines: [{ type: "meta", text: `已新建 SSH channel (${srv.user}@${srv.host})` }]
          });
          state.activeSession = id;
          render();
        } else if (act === "run-agent") {
          startAgentSimulation();
        } else if (act === "interrupt-agent") {
          interruptAgent();
        } else if (act === "kill-cli") {
          state.cliEnabled = false;
          stopAgentStream("[熔断] 已立即断开所有本地 CLI 控制连接");
          showToast("已一键熔断并关闭本地 CLI 控制面");
        } else if (act === "open-file") {
          const fname = btn.dataset.file;
          const fileObj = currentServer().files.find((f) => f.name === fname);
          if (fileObj) {
            state.editingFile = fileObj;
            state.editingContent = FILE_CONTENTS[fname] || `# ${fname}\n# 合成演示文件内容\n`;
            state.editingDirty = false;
            renderWorkspaceBody();
          }
        } else if (act === "close-editor") {
          state.editingFile = null;
          renderWorkspaceBody();
        } else if (act === "save-editor") {
          if (state.editingFile) {
            FILE_CONTENTS[state.editingFile.name] = state.editingContent;
            state.editingDirty = false;
            showToast(`已通过 SFTP 保存 ${state.editingFile.name}`);
            renderWorkspaceBody();
          }
        } else if (act === "docker-toggle") {
          const c = currentServer().containers.find((x) => x.id === btn.dataset.cid);
          if (c) {
            c.status = "running";
            c.uptime = "Up 1 second";
            showToast(`容器 ${c.name} 已启动/重启`);
            renderWorkspaceBody();
          }
        } else if (act === "docker-exec") {
          const cname = btn.dataset.cname;
          const list = currentSessions();
          const id = `exec-${Date.now()}`;
          list.push({
            id,
            title: `exec:${cname}`,
            isAgent: false,
            lines: [
              { type: "meta", text: `docker exec -it ${cname} /bin/sh` },
              { type: "ok", text: `/ # 已进入容器 ${cname}` }
            ]
          });
          state.activeTab = "terminal";
          state.activeSession = id;
          render();
        } else if (act === "connect-server") {
          const srv = currentServer();
          srv.status = "connected";
          srv.connectedFor = "刚刚";
          srv.cpu = 14;
          srv.mem = 41;
          srv.load = "0.21, 0.18, 0.15";
          srv.cpuSeries = [10, 12, 14, 13, 15, 14, 14, 13, 15, 14, 14, 14, 14, 14, 14];
          srv.memSeries = [40, 40, 41, 41, 41, 41, 41, 41, 41, 41, 41, 41, 41, 41, 41];
          showToast(`已通过 SSH 连接至 ${srv.name}`);
          render();
        } else if (act === "open-palette") {
          state.paletteOpen = true;
          state.paletteQuery = "";
          renderPalette();
        } else if (act === "close-palette") {
          state.paletteOpen = false;
          renderPalette();
        } else if (act === "toggle-theme") {
          state.themeMode = state.themeMode === "dark" ? "light" : "dark";
          render();
        } else if (act === "toggle-term-light") {
          state.terminalLight = !state.terminalLight;
          render();
        } else if (act === "toast") {
          showToast(btn.dataset.msg || "演示操作");
        }
        return;
      }

      const pItem = e.target.closest("[data-palette-action]");
      if (pItem) {
        const a = pItem.dataset.paletteAction;
        const v = pItem.dataset.paletteVal;
        state.paletteOpen = false;
        if (a === "select-server") {
          state.serverId = v;
          state.activeSession = currentSessions()[0].id;
        } else if (a === "run-agent") {
          startAgentSimulation();
          return;
        } else if (a === "toggle-split") {
          state.splitOpen = !state.splitOpen;
          if (state.splitOpen) state.activeTab = "terminal";
        } else if (a === "select-tab") {
          state.activeTab = v;
        }
        render();
      }
    });

    document.addEventListener("change", (e) => {
      if (e.target.matches('[data-action="toggle-cli"]')) {
        state.cliEnabled = e.target.checked;
        if (!state.cliEnabled) {
          stopAgentStream("[IPC 已关闭] 外部 CLI 控制已禁用");
          showToast("已关闭本地 CLI 控制面");
        } else {
          showToast("已开启本地 CLI 控制面（仅限本机当前用户）");
          renderTopAndStatus();
        }
      }
    });

    document.addEventListener("input", (e) => {
      if (e.target.id === "sidebar-search-input") {
        state.search = e.target.value;
        const pos = e.target.selectionStart;
        renderSidebar();
        const next = document.getElementById("sidebar-search-input");
        if (next) {
          next.focus();
          next.setSelectionRange(pos, pos);
        }
      } else if (e.target.id === "palette-input") {
        state.paletteQuery = e.target.value;
        renderPalette();
      } else if (e.target.id === "code-editor-textarea") {
        state.editingContent = e.target.value;
        state.editingDirty = true;
        const preview = document.querySelector(".code-preview-layer");
        if (preview) preview.innerHTML = highlightCode(state.editingContent);
      }
    });

    document.addEventListener("submit", (e) => {
      if (e.target.id === "term-input-form") {
        e.preventDefault();
        const inp = document.getElementById("term-cmd-input");
        const val = inp.value.trim();
        if (!val) return;
        inp.value = "";
        interruptAgent(val);
      }
    });

    document.addEventListener("keydown", (e) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        state.paletteOpen = !state.paletteOpen;
        state.paletteQuery = "";
        renderPalette();
      } else if (e.key === "Escape" && state.paletteOpen) {
        state.paletteOpen = false;
        renderPalette();
      } else if (e.ctrlKey && e.key.toLowerCase() === "c" && state.agentRunning) {
        e.preventDefault();
        interruptAgent();
      } else if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "s" && state.editingFile) {
        e.preventDefault();
        FILE_CONTENTS[state.editingFile.name] = state.editingContent;
        state.editingDirty = false;
        showToast(`已通过 SFTP 保存 ${state.editingFile.name}`);
        renderWorkspaceBody();
      }
    });

    // Drag-resizable split pane
    let dragging = false;
    document.addEventListener("mousedown", (e) => {
      if (e.target.closest("#split-resizer")) {
        dragging = true;
        document.body.classList.add("is-resizing");
      }
    });
    document.addEventListener("mousemove", (e) => {
      if (!dragging) return;
      const layout = document.querySelector(".split-layout");
      if (!layout) return;
      const rect = layout.getBoundingClientRect();
      const raw = (e.clientX - rect.left) / rect.width;
      state.splitRatio = Math.max(0.35, Math.min(0.75, raw));
      const p1 = layout.querySelector(".split-primary");
      const p2 = layout.querySelector(".split-secondary");
      if (p1 && p2) {
        p1.style.width = `${(state.splitRatio * 100).toFixed(2)}%`;
        p2.style.width = `${((1 - state.splitRatio) * 100).toFixed(2)}%`;
      }
    });
    document.addEventListener("mouseup", () => {
      if (dragging) {
        dragging = false;
        document.body.classList.remove("is-resizing");
      }
    });
  }

  initSessions();
  bindGlobalEvents();
  document.addEventListener("DOMContentLoaded", render);
})();
