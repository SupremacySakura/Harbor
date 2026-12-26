use std::ffi::OsString;
use std::path::PathBuf;

use clap::{Args, Parser, Subcommand, ValueEnum};
use harbor_ipc::ControlCommand;

/// Environment variable providing the default agent name for `harbor term open`.
pub const AGENT_NAME_ENV: &str = "HARBOR_AGENT_NAME";

/// Default timeout (in milliseconds) when waiting for Harbor desktop after `--launch`.
pub const DEFAULT_LAUNCH_TIMEOUT_MS: u64 = 10_000;

/// Harbor local CLI control plane for external AI agents and automation.
#[derive(Debug, Parser)]
#[command(name = "harbor", version, about)]
pub struct Cli {
    /// Emit machine-readable JSON to stdout (and structured JSON errors to stderr).
    #[arg(long, global = true)]
    pub json: bool,

    /// Override the Harbor desktop IPC endpoint path (Unix socket) or pipe name (Windows).
    #[arg(long, global = true, value_name = "PATH_OR_PIPE")]
    pub endpoint: Option<String>,

    /// Automatically launch Harbor desktop if it is not running and wait until ready.
    #[arg(long, global = true)]
    pub launch: bool,

    /// Maximum time to wait (in milliseconds) for Harbor desktop to start when using --launch.
    #[arg(
        long,
        global = true,
        value_name = "MS",
        default_value_t = DEFAULT_LAUNCH_TIMEOUT_MS
    )]
    pub launch_timeout_ms: u64,

    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Show Harbor desktop IPC and runtime status.
    Status,
    /// Manage saved SSH servers.
    Server {
        #[command(subcommand)]
        command: ServerCommands,
    },
    /// Manage server groups.
    Group {
        #[command(subcommand)]
        command: GroupCommands,
    },
    /// Open, inspect, control, and close Harbor terminal sessions.
    Term {
        #[command(subcommand)]
        command: TermCommands,
    },
    /// Browse, read, and write remote files over SFTP.
    File {
        #[command(subcommand)]
        command: FileCommands,
    },
    /// Fetch a system monitor snapshot for a server.
    Monitor {
        /// Server ID or unique server name.
        server: String,
    },
    /// Inspect and control Docker containers on a server.
    Docker {
        #[command(subcommand)]
        command: DockerCommands,
    },
}

#[derive(Debug, Subcommand)]
pub enum ServerCommands {
    /// List configured servers without exposing credentials.
    List,
    /// Add server metadata in pending-credential state (configure secrets in Harbor desktop).
    Add {
        /// Display name for the server.
        #[arg(long)]
        name: String,
        /// Hostname or IP address.
        #[arg(long)]
        host: String,
        /// SSH port number.
        #[arg(long, default_value_t = 22)]
        port: u32,
        /// SSH login username.
        #[arg(long)]
        user: String,
        /// Authentication method (credential is configured later in Harbor desktop Keychain UI).
        #[arg(long, value_enum, default_value_t = AuthTypeArg::Key)]
        auth_type: AuthTypeArg,
        /// Optional group ID or name.
        #[arg(long)]
        group: Option<String>,
        /// Pin this server as a favorite.
        #[arg(long)]
        favorite: bool,
    },
    /// Update metadata of an existing server (never accepts passwords or keys).
    Update {
        /// Server ID or unique server name.
        server: String,
        /// New display name.
        #[arg(long)]
        name: Option<String>,
        /// New hostname or IP address.
        #[arg(long)]
        host: Option<String>,
        /// New SSH port number.
        #[arg(long)]
        port: Option<u32>,
        /// New SSH login username.
        #[arg(long)]
        user: Option<String>,
        /// New authentication method.
        #[arg(long, value_enum)]
        auth_type: Option<AuthTypeArg>,
        /// Move server into this group (ID or name).
        #[arg(long, conflicts_with = "clear_group")]
        group: Option<String>,
        /// Remove server from its current group.
        #[arg(long)]
        clear_group: bool,
        /// Set or unset favorite flag (true or false).
        #[arg(long, value_name = "BOOL")]
        favorite: Option<bool>,
    },
    /// Delete a server from Harbor (disconnects first if active).
    Delete {
        /// Server ID or unique server name.
        server: String,
    },
    /// Connect to a server in the Harbor desktop app.
    Connect {
        /// Server ID or unique server name.
        server: String,
    },
    /// Disconnect from a server in the Harbor desktop app.
    Disconnect {
        /// Server ID or unique server name.
        server: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum GroupCommands {
    /// List configured server groups.
    List,
    /// Create a new server group.
    Add {
        /// Group name.
        name: String,
        /// Manual sort order (ascending).
        #[arg(long, default_value_t = 0)]
        sort_order: i64,
    },
    /// Delete a server group (keeps member servers ungrouped).
    Delete {
        /// Group ID or name.
        group: String,
    },
}

/// Supported SSH authentication methods for server metadata commands.
#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
pub enum AuthTypeArg {
    Key,
    Password,
}

impl AuthTypeArg {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Key => "key",
            Self::Password => "password",
        }
    }
}

#[derive(Debug, Subcommand)]
pub enum TermCommands {
    /// List open terminal sessions.
    List {
        /// Optional server ID or name filter.
        #[arg(long)]
        server: Option<String>,
    },
    /// Open a new terminal session on a server.
    Open {
        /// Server ID or unique server name.
        server: String,
        /// Optional terminal tab title.
        #[arg(long)]
        title: Option<String>,
        /// Mark the terminal as a human session instead of an AI agent session.
        #[arg(long)]
        human: bool,
        /// Agent name displayed on the terminal tab (defaults to HARBOR_AGENT_NAME).
        #[arg(long)]
        agent_name: Option<String>,
        /// Do not focus the newly opened terminal in the Harbor UI.
        #[arg(long)]
        no_focus: bool,
        /// Open the terminal in a split pane.
        #[arg(long)]
        split: bool,
        /// Initial terminal width in columns.
        #[arg(long)]
        cols: Option<u32>,
        /// Initial terminal height in rows.
        #[arg(long)]
        rows: Option<u32>,
    },
    /// Send input text to an open terminal session.
    Send {
        /// Terminal session ID.
        session_id: String,
        /// Input text to send.
        input: String,
        /// Do not append a trailing newline.
        #[arg(long)]
        no_newline: bool,
        /// Do not focus the terminal in the Harbor UI.
        #[arg(long)]
        no_focus: bool,
    },
    /// Read recent output from a terminal session.
    Read {
        /// Terminal session ID.
        session_id: String,
        /// Maximum number of trailing lines to return.
        #[arg(long)]
        lines: Option<usize>,
    },
    /// Wait for a pattern, idle period, or timeout on a terminal session.
    Wait {
        /// Terminal session ID.
        session_id: String,
        /// Substring or pattern to wait for.
        #[arg(long)]
        pattern: Option<String>,
        /// Wait until output has been idle for this many milliseconds.
        #[arg(long)]
        idle_ms: Option<u64>,
        /// Maximum time to wait in milliseconds.
        #[arg(long)]
        timeout_ms: Option<u64>,
    },
    /// Close an open terminal session.
    Close {
        /// Terminal session ID.
        session_id: String,
    },
    /// Focus an open terminal session in the Harbor UI.
    Focus {
        /// Terminal session ID.
        session_id: String,
        /// Optional server ID or name owning the session.
        #[arg(long)]
        server: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
pub enum FileCommands {
    /// List entries in a remote directory.
    List {
        /// Server ID or unique server name.
        server: String,
        /// Remote directory path.
        path: String,
    },
    /// Read a remote UTF-8 text file.
    Read {
        /// Server ID or unique server name.
        server: String,
        /// Remote file path.
        path: String,
    },
    /// Write a remote UTF-8 text file.
    Write {
        /// Server ID or unique server name.
        server: String,
        /// Remote file path.
        path: String,
        #[command(flatten)]
        source: FileWriteSource,
        /// Optional expected SHA-256 hex digest for optimistic concurrency control.
        #[arg(long)]
        expected_sha256: Option<String>,
    },
}

#[derive(Debug, Args)]
#[group(required = true, multiple = false)]
pub struct FileWriteSource {
    /// Literal UTF-8 content to write.
    #[arg(long)]
    pub content: Option<String>,
    /// Path to a local UTF-8 file whose contents should be uploaded.
    #[arg(long, value_name = "LOCAL_PATH")]
    pub from_file: Option<PathBuf>,
}

#[derive(Debug, Subcommand)]
pub enum DockerCommands {
    /// List Docker containers on a server.
    List {
        /// Server ID or unique server name.
        server: String,
    },
    /// Fetch logs from a Docker container.
    Logs {
        /// Server ID or unique server name.
        server: String,
        /// Container ID or name.
        container: String,
        /// Number of trailing log lines to return.
        #[arg(long)]
        tail: Option<u32>,
    },
    /// Start a Docker container.
    Start {
        /// Server ID or unique server name.
        server: String,
        /// Container ID or name.
        container: String,
    },
    /// Stop a Docker container.
    Stop {
        /// Server ID or unique server name.
        server: String,
        /// Container ID or name.
        container: String,
    },
    /// Restart a Docker container.
    Restart {
        /// Server ID or unique server name.
        server: String,
        /// Container ID or name.
        container: String,
    },
}

/// Supported Docker lifecycle actions (re-exported helper for clarity/tests).
#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
pub enum DockerActionArg {
    Start,
    Stop,
    Restart,
}

impl DockerActionArg {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Stop => "stop",
            Self::Restart => "restart",
        }
    }
}

/// Convert a parsed [`Commands`] value into an IPC [`ControlCommand`].
pub fn build_command(command: Commands) -> Result<ControlCommand, String> {
    build_command_with_env(command, std::env::var(AGENT_NAME_ENV).ok())
}

/// Convert a parsed [`Commands`] value into an IPC [`ControlCommand`] using an explicit
/// `HARBOR_AGENT_NAME` fallback value (useful for deterministic unit tests).
pub fn build_command_with_env(
    command: Commands,
    env_agent_name: Option<String>,
) -> Result<ControlCommand, String> {
    let ipc_command = match command {
        Commands::Status => ControlCommand::Status,
        Commands::Server { command } => match command {
            ServerCommands::List => ControlCommand::ServerList,
            ServerCommands::Add {
                name,
                host,
                port,
                user,
                auth_type,
                group,
                favorite,
            } => ControlCommand::ServerAdd {
                name,
                host,
                port,
                user,
                auth_type: auth_type.as_str().to_owned(),
                group,
                favorite,
            },
            ServerCommands::Update {
                server,
                name,
                host,
                port,
                user,
                auth_type,
                group,
                clear_group,
                favorite,
            } => ControlCommand::ServerUpdate {
                server,
                name,
                host,
                port,
                user,
                auth_type: auth_type.map(|a| a.as_str().to_owned()),
                group,
                clear_group,
                favorite,
            },
            ServerCommands::Delete { server } => ControlCommand::ServerDelete { server },
            ServerCommands::Connect { server } => ControlCommand::ServerConnect { server },
            ServerCommands::Disconnect { server } => ControlCommand::ServerDisconnect { server },
        },
        Commands::Group { command } => match command {
            GroupCommands::List => ControlCommand::GroupList,
            GroupCommands::Add { name, sort_order } => {
                ControlCommand::GroupAdd { name, sort_order }
            }
            GroupCommands::Delete { group } => ControlCommand::GroupDelete { group },
        },
        Commands::Term { command } => match command {
            TermCommands::List { server } => ControlCommand::TerminalList { server },
            TermCommands::Open {
                server,
                title,
                human,
                agent_name,
                no_focus,
                split,
                cols,
                rows,
            } => ControlCommand::TerminalOpen {
                server,
                title,
                is_agent: !human,
                agent_name: agent_name.or_else(|| env_agent_name.filter(|v| !v.is_empty())),
                focus: !no_focus,
                split,
                cols,
                rows,
            },
            TermCommands::Send {
                session_id,
                input,
                no_newline,
                no_focus,
            } => ControlCommand::TerminalSend {
                session_id,
                input,
                append_newline: !no_newline,
                focus: !no_focus,
            },
            TermCommands::Read { session_id, lines } => {
                ControlCommand::TerminalRead { session_id, lines }
            }
            TermCommands::Wait {
                session_id,
                pattern,
                idle_ms,
                timeout_ms,
            } => ControlCommand::TerminalWait {
                session_id,
                pattern,
                idle_ms,
                timeout_ms,
            },
            TermCommands::Close { session_id } => ControlCommand::TerminalClose { session_id },
            TermCommands::Focus { server, session_id } => {
                ControlCommand::TerminalFocus { server, session_id }
            }
        },
        Commands::File { command } => match command {
            FileCommands::List { server, path } => ControlCommand::FileList { server, path },
            FileCommands::Read { server, path } => ControlCommand::FileRead { server, path },
            FileCommands::Write {
                server,
                path,
                source,
                expected_sha256,
            } => {
                let content = match (source.content, source.from_file) {
                    (Some(content), None) => content,
                    (None, Some(local_path)) => {
                        std::fs::read_to_string(&local_path).map_err(|err| {
                            format!(
                                "failed to read local file '{}': {err}",
                                local_path.display()
                            )
                        })?
                    }
                    _ => {
                        return Err(
                            "exactly one of --content or --from-file must be provided".to_owned()
                        );
                    }
                };
                ControlCommand::FileWrite {
                    server,
                    path,
                    content,
                    expected_sha256,
                }
            }
        },
        Commands::Monitor { server } => ControlCommand::MonitorSnapshot { server },
        Commands::Docker { command } => match command {
            DockerCommands::List { server } => ControlCommand::DockerList { server },
            DockerCommands::Logs {
                server,
                container,
                tail,
            } => ControlCommand::DockerLogs {
                server,
                container,
                tail,
            },
            DockerCommands::Start { server, container } => ControlCommand::DockerAction {
                server,
                container,
                action: DockerActionArg::Start.as_str().to_owned(),
            },
            DockerCommands::Stop { server, container } => ControlCommand::DockerAction {
                server,
                container,
                action: DockerActionArg::Stop.as_str().to_owned(),
            },
            DockerCommands::Restart { server, container } => ControlCommand::DockerAction {
                server,
                container,
                action: DockerActionArg::Restart.as_str().to_owned(),
            },
        },
    };

    Ok(ipc_command)
}

/// Detect whether `--json` was explicitly supplied before `--` in raw CLI arguments.
/// Used to emit structured JSON errors even when argument parsing itself fails.
pub fn has_json_flag(args: &[OsString]) -> bool {
    for arg in args.iter().skip(1) {
        if arg == "--" {
            break;
        }
        if arg == "--json" {
            return true;
        }
    }
    false
}
