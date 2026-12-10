//! CLI, runtime, configuration and dependency initialization.

use std::process::ExitCode;
use std::sync::Arc;

use clap::{Parser, ValueEnum};

use file_tools::config::Config;
use file_tools::features::discovery::ToolMode;
use file_tools::features::server_state::FileToolsServer;
use file_tools::server::{check_unique, ServerInfo};
use file_tools::shared::file_io::write_coordinator::WriteCoordinator;
use rmcp::transport::streamable_http_server::{
    session::local::LocalSessionManager, StreamableHttpServerConfig, StreamableHttpService,
};

#[derive(Debug, Clone, Copy, ValueEnum)]
enum Transport {
    Stdio,
    Http,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum Command {
    /// Run the MCP server (default).
    Serve,
    /// Measure the engine directly, without the MCP transport.
    Bench,
    /// Print the complete generated Markdown tool catalog.
    Catalog,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum CliToolMode {
    Discovery,
    Full,
}

#[derive(Debug, Parser)]
#[command(name = "file-tools", version, about = "MCP server cho thao tác CSV")]
struct Cli {
    /// Command: serve (default), bench, or catalog.
    #[arg(long, value_enum, default_value = "serve")]
    command: Command,

    /// Public MCP tool catalog: compact discovery tools or the full catalog.
    #[arg(long, value_enum, default_value = "discovery")]
    tool_mode: CliToolMode,

    /// CSV path for `bench`.
    #[arg(long)]
    csv: Option<std::path::PathBuf>,

    /// Number of measured runs for `bench`.
    #[arg(long, default_value_t = 10)]
    runs: usize,

    /// Number of warm-up runs for `bench`.
    #[arg(long, default_value_t = 3)]
    warmup: usize,

    /// Bật auto-save trong `bench`.
    #[arg(long)]
    autosave: bool,

    /// Thread count for the CSV reader in `bench` (defaults to Polars).
    #[arg(long)]
    read_threads: Option<usize>,

    /// Enable rechunk after reading CSV in `bench`.
    #[arg(long)]
    read_rechunk: bool,

    /// Enable the CSV reader's low-memory mode in `bench`.
    #[arg(long)]
    read_low_memory: bool,

    /// Use the benchmark fixture's fixed schema (only to measure inference).
    #[arg(long)]
    fixture_schema: bool,

    /// Chunk size for the CSV reader in `bench`.
    #[arg(long)]
    read_chunk_size: Option<usize>,

    /// Arrow IPC cache for repeated CSV reads (benchmark/prototype only).
    #[arg(long)]
    cache_dir: Option<std::path::PathBuf>,

    /// Total size limit for Arrow IPC files (default 2 GiB; 0 to clear/disable the cache).
    #[arg(long, default_value_t = 2 * 1024 * 1024 * 1024u64)]
    cache_max_bytes: u64,

    /// Measure load only, without filter/edit/save/sort/group.
    #[arg(long)]
    load_only: bool,

    /// Transport: stdio cho client cục bộ, http cho Streamable HTTP.
    #[arg(long, value_enum, default_value = "stdio")]
    transport: Transport,

    /// Host cho HTTP. Chỉ chấp nhận loopback.
    #[arg(long, default_value = "127.0.0.1")]
    host: String,

    /// Port cho HTTP.
    #[arg(long, default_value_t = 8000)]
    port: u16,

    /// Mức log.
    #[arg(long, default_value = "info")]
    log_level: String,
}

fn main() -> ExitCode {
    let cli = Cli::parse();

    // Log to stderr so stdio's stdout only carries protocol data.
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new(&cli.log_level));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .init();

    // Bench command: measure the engine directly, without opening a transport.
    if matches!(cli.command, Command::Bench) {
        let Some(csv) = cli.csv else {
            eprintln!("bench cần --csv <path>");
            return ExitCode::FAILURE;
        };
        let rt = match tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
        {
            Ok(rt) => rt,
            Err(e) => {
                eprintln!("không tạo được runtime: {e}");
                return ExitCode::FAILURE;
            }
        };
        return match rt.block_on(file_tools::bench::run(
            csv,
            cli.runs,
            cli.warmup,
            cli.autosave,
            file_tools::bench::ReadOptions {
                threads: cli.read_threads,
                rechunk: cli.read_rechunk,
                low_memory: cli.read_low_memory,
                fixture_schema: cli.fixture_schema,
                chunk_size: cli.read_chunk_size,
            },
            file_tools::bench::CacheOptions {
                dir: cli.cache_dir,
                max_bytes: cli.cache_max_bytes,
            },
            cli.load_only,
        )) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("bench lỗi: {e}");
                ExitCode::FAILURE
            }
        };
    }
    if matches!(cli.command, Command::Catalog) {
        print!("{}", FileToolsServer::tool_catalog_markdown());
        return ExitCode::SUCCESS;
    }

    // Read and validate configuration before opening the transport.
    let config = match Config::from_env() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("cấu hình không hợp lệ: {e}");
            return ExitCode::FAILURE;
        }
    };

    // Check for duplicate tool names before inserting routes.
    let registrations = FileToolsServer::registered_tool_names()
        .into_iter()
        .map(|name| file_tools::server::ToolRegistration {
            name,
            feature: "registry".into(),
        })
        .collect::<Vec<_>>();
    if let Err(e) = check_unique(&registrations) {
        eprintln!("khởi động thất bại: {e}");
        return ExitCode::FAILURE;
    }

    // One coordinator shared across the whole server.
    let coordinator = Arc::new(WriteCoordinator::new());
    let info = ServerInfo::from_config(&config);

    tracing::info!(
        version = info.version,
        max_file_size_mb = info.max_file_size_mb,
        session_timeout_minutes = info.session_timeout_minutes,
        max_sessions = info.max_sessions,
        tools = registrations.len(),
        "khởi động file-tools"
    );

    match cli.transport {
        Transport::Stdio => {
            tracing::info!("transport stdio");
            let rt = match tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
            {
                Ok(rt) => rt,
                Err(e) => {
                    eprintln!("không tạo được runtime: {e}");
                    return ExitCode::FAILURE;
                }
            };
            rt.block_on(async move {
                let mode = match cli.tool_mode {
                    CliToolMode::Discovery => ToolMode::Discovery,
                    CliToolMode::Full => ToolMode::Full,
                };
                let service = FileToolsServer::new_with_mode(&config, coordinator, mode);
                match rmcp::serve_server(service, rmcp::transport::stdio()).await {
                    Ok(running) => {
                        if let Err(e) = running.waiting().await {
                            eprintln!("lỗi khi chạy server: {e}");
                        }
                    }
                    Err(e) => {
                        eprintln!("không khởi động được MCP server: {e}");
                    }
                }
            });
            ExitCode::SUCCESS
        }
        Transport::Http => {
            if !is_loopback(&cli.host) {
                eprintln!(
                    "từ chối bind ngoài loopback: {} (chỉ hỗ trợ 127.0.0.1 hoặc ::1)",
                    cli.host
                );
                return ExitCode::FAILURE;
            }
            let mode = match cli.tool_mode {
                CliToolMode::Discovery => ToolMode::Discovery,
                CliToolMode::Full => ToolMode::Full,
            };
            let bind_address = format_socket_address(&cli.host, cli.port);
            let allowed_host = bind_address.clone();
            let http_config = StreamableHttpServerConfig::default()
                .with_allowed_hosts([allowed_host])
                .enforce_origin_validation();
            let session_manager = Arc::new(LocalSessionManager::default());
            let service = StreamableHttpService::new(
                move || {
                    Ok(FileToolsServer::new_with_mode(
                        &config,
                        Arc::clone(&coordinator),
                        mode,
                    ))
                },
                session_manager,
                http_config,
            );
            let router = axum::Router::new().nest_service("/mcp", service);
            let rt = match tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
            {
                Ok(rt) => rt,
                Err(e) => {
                    eprintln!("không tạo được runtime: {e}");
                    return ExitCode::FAILURE;
                }
            };
            match rt.block_on(async move {
                let listener = tokio::net::TcpListener::bind(&bind_address).await?;
                tracing::info!(
                    endpoint = %format!("http://{bind_address}/mcp"),
                    "transport Streamable HTTP listening"
                );
                axum::serve(listener, router)
                    .with_graceful_shutdown(shutdown_signal())
                    .await
            }) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("HTTP server error: {e}");
                    ExitCode::FAILURE
                }
            }
        }
    }
}

fn is_loopback(host: &str) -> bool {
    matches!(host, "127.0.0.1" | "::1" | "localhost")
}

fn format_socket_address(host: &str, port: u16) -> String {
    if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
}
