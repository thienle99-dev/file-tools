//! CLI, runtime, cấu hình và khởi tạo dependency.

use std::process::ExitCode;
use std::sync::Arc;

use clap::{Parser, ValueEnum};

use file_tools::config::Config;
use file_tools::features::csv::tools::CsvServer;
use file_tools::server::{check_unique, ServerInfo};
use file_tools::shared::file_io::write_coordinator::WriteCoordinator;

#[derive(Debug, Clone, Copy, ValueEnum)]
enum Transport {
    Stdio,
    Http,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum Command {
    /// Chạy MCP server (mặc định).
    Serve,
    /// Đo engine trực tiếp, không qua MCP transport.
    Bench,
}

#[derive(Debug, Parser)]
#[command(name = "file-tools", version, about = "MCP server cho thao tác CSV")]
struct Cli {
    /// Lệnh: serve (mặc định) hoặc bench.
    #[arg(long, value_enum, default_value = "serve")]
    command: Command,

    /// Đường dẫn CSV cho `bench`.
    #[arg(long)]
    csv: Option<std::path::PathBuf>,

    /// Số lượt đo cho `bench`.
    #[arg(long, default_value_t = 10)]
    runs: usize,

    /// Số lượt warm-up cho `bench`.
    #[arg(long, default_value_t = 3)]
    warmup: usize,

    /// Bật auto-save trong `bench`.
    #[arg(long)]
    autosave: bool,

    /// Số thread cho CSV reader trong `bench` (mặc định theo Polars).
    #[arg(long)]
    read_threads: Option<usize>,

    /// Bật rechunk sau khi đọc CSV trong `bench`.
    #[arg(long)]
    read_rechunk: bool,

    /// Bật chế độ low-memory của CSV reader trong `bench`.
    #[arg(long)]
    read_low_memory: bool,

    /// Dùng schema cố định của fixture benchmark (chỉ để đo inference).
    #[arg(long)]
    fixture_schema: bool,

    /// Kích thước chunk cho CSV reader trong `bench`.
    #[arg(long)]
    read_chunk_size: Option<usize>,

    /// Cache Arrow IPC cho các lần đọc CSV lặp lại (chỉ benchmark/prototype).
    #[arg(long)]
    cache_dir: Option<std::path::PathBuf>,

    /// Giới hạn tổng dung lượng file Arrow IPC (mặc định 2 GiB; 0 để xóa/tắt cache).
    #[arg(long, default_value_t = 2 * 1024 * 1024 * 1024u64)]
    cache_max_bytes: u64,

    /// Chỉ đo load, không chạy filter/edit/save/sort/group.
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

    // Log ra stderr để stdout của stdio chỉ chứa dữ liệu protocol.
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new(&cli.log_level));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .init();

    // Lệnh bench: đo engine trực tiếp, không mở transport.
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
            cli.read_threads,
            cli.read_rechunk,
            cli.read_low_memory,
            cli.fixture_schema,
            cli.read_chunk_size,
            cli.cache_dir,
            cli.cache_max_bytes,
            cli.load_only,
        )) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("bench lỗi: {e}");
                ExitCode::FAILURE
            }
        };
    }

    // Đọc và validate cấu hình trước khi mở transport.
    let config = match Config::from_env() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("cấu hình không hợp lệ: {e}");
            return ExitCode::FAILURE;
        }
    };

    // Kiểm tra trùng tên tool trước khi chèn route.
    let registrations = file_tools::features::csv::registrations();
    if let Err(e) = check_unique(&registrations) {
        eprintln!("khởi động thất bại: {e}");
        return ExitCode::FAILURE;
    }

    // Một coordinator dùng chung cho toàn server.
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
                let service = CsvServer::new(&config, coordinator);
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
            // Streamable HTTP thuộc Phase 3.
            eprintln!("transport http chưa được triển khai (thuộc Phase 3)");
            ExitCode::FAILURE
        }
    }
}

fn is_loopback(host: &str) -> bool {
    matches!(host, "127.0.0.1" | "::1" | "localhost")
}
