#![forbid(unsafe_code)]

use std::sync::{Arc, Mutex};

use gpui_kit::{
    AppContext as _, Bounds, SharedString, TitlebarOptions, WindowBounds, WindowOptions, px, size,
};
use harbor_app_core::CoreServices;
use harbor_gpui::HarborApp;
use harbor_gpui::ipc_bridge::HarborIpcHandler;
use harbor_gpui::state::new_session_registry;
use harbor_gpui::theme::apply_obsidian_theme;
use harbor_gpui::tokio_bridge::init_tokio;
use harbor_ipc::{CliControlGate, IpcEndpoint, IpcServer};
use tokio::sync::mpsc;

fn main() {
    let runtime = Arc::new(
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("failed to initialize Tokio runtime"),
    );

    let services = runtime
        .block_on(CoreServices::open_default())
        .expect("failed to open Harbor CoreServices database");

    let session_registry = new_session_registry();
    // Keep IPC disabled until the main GPUI window and HarborApp view are ready.
    let cli_gate = CliControlGate::new(false);
    let (ui_tx, ui_rx) = mpsc::unbounded_channel();

    let ipc_server = runtime.block_on(async {
        let endpoint = match IpcEndpoint::default_for_current_user() {
            Ok(ep) => ep,
            Err(err) => {
                eprintln!("[harbor-desktop] failed to resolve IPC endpoint: {err}");
                return None;
            }
        };
        let label = endpoint.display_label();
        let handler = Arc::new(HarborIpcHandler::new(
            services.clone(),
            session_registry.clone(),
            cli_gate.clone(),
            label,
            ui_tx,
        ));
        match IpcServer::bind(endpoint, cli_gate.clone(), handler).await {
            Ok(server) => Some(server),
            Err(err) => {
                eprintln!("[harbor-desktop] IPC listener unavailable: {err}");
                None
            }
        }
    });
    let ipc_bound = ipc_server.is_some();
    let ipc_holder = Arc::new(Mutex::new(ipc_server));
    let ui_rx_holder = Arc::new(Mutex::new(Some(ui_rx)));

    let services_for_app = services.clone();
    let services_for_shutdown = services.clone();
    let rt_for_app = runtime.clone();
    let ipc_for_shutdown = ipc_holder.clone();

    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .with_quit_mode(gpui_kit::QuitMode::LastWindowClosed)
        .run(move |cx| {
            gpui_kit::init(cx);
            apply_obsidian_theme(cx);
            init_tokio(cx, rt_for_app.clone());

            let cli_gate_close = cli_gate.clone();
            cx.on_window_closed(move |cx, _window_id| {
                if cx.windows().is_empty() {
                    cli_gate_close.trigger_kill_switch();
                    cx.quit();
                }
            })
            .detach();

            let bounds = Bounds::centered(None, size(px(1440.0), px(900.0)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(1024.0), px(700.0))),
                titlebar: Some(TitlebarOptions {
                    title: Some(SharedString::from("Harbor")),
                    ..Default::default()
                }),
                focus: true,
                show: true,
                ..Default::default()
            };

            let services_win = services_for_app.clone();
            let cli_gate_win = cli_gate.clone();
            let registry_win = session_registry.clone();
            let ui_rx_win = ui_rx_holder.clone();

            let open_task = gpui_kit::open_window(options, cx, move |window, cx| {
                let ui_rx = ui_rx_win
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .take()
                    .expect("Harbor window opened more than once");
                cx.new(|cx| {
                    HarborApp::new(
                        services_win,
                        cli_gate_win,
                        registry_win,
                        ipc_bound,
                        ui_rx,
                        window,
                        cx,
                    )
                })
            });

            let cli_gate_open = cli_gate.clone();
            cx.spawn(async move |cx| match open_task.await {
                Ok((_window, _view)) => {
                    if ipc_bound {
                        cli_gate_open.set_enabled(true);
                    }
                }
                Err(err) => {
                    eprintln!("[harbor-desktop] failed to open main window: {err}");
                    cli_gate_open.trigger_kill_switch();
                    cx.update(|cx| cx.quit());
                }
            })
            .detach();
        });

    // Cleanly shut down IPC server and CoreServices on exit.
    runtime.block_on(async move {
        let server = ipc_for_shutdown
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take();
        if let Some(server) = server {
            server.shutdown().await;
        }
        services_for_shutdown.shutdown().await;
    });
}
