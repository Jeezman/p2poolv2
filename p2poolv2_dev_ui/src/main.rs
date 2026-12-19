// SPDX-FileCopyrightText: 2026 P2Poolv2 Developers (see AUTHORS)
//
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Entry point for the local P2Poolv2 Dev UI server.

use clap::Parser;
use p2poolv2_dev_ui::process_manager::ProcessManagerHandle;
use p2poolv2_dev_ui::routes::{self, AppState};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;
use tokio::net::TcpListener;
use tracing::{info, warn};

/// Default localhost port for the Control Center UI and API.
const DEFAULT_CONTROL_PORT: u16 = 47884;

#[derive(Debug, Parser)]
#[command(name = "p2poolv2_dev_ui", about = "Local developer UI for P2Poolv2")]
struct CliArgs {
    /// Port to listen on (always bound to 127.0.0.1).
    #[arg(long, default_value_t = DEFAULT_CONTROL_PORT)]
    port: u16,

    /// Workspace root containing config-*.toml and docker/docker-compose.yml.
    #[arg(long, default_value = ".")]
    workspace_dir: PathBuf,

    /// Built frontend static directory (Vite dist/).
    #[arg(long)]
    ui_dir: Option<PathBuf>,

    /// Explicit path to the compiled `p2poolv2` binary.
    #[arg(long)]
    p2pool_bin: Option<PathBuf>,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let args = CliArgs::parse();
    let workspace_dir = args
        .workspace_dir
        .canonicalize()
        .unwrap_or(args.workspace_dir);
    let ui_dir = args.ui_dir.unwrap_or_else(|| {
        workspace_dir
            .join("p2poolv2_dev_ui")
            .join("ui")
            .join("dist")
    });

    if !ui_dir.is_dir() {
        warn!(
            "Frontend dist directory {} not found. Run `just dev-ui-build` or use Vite dev server.",
            ui_dir.display()
        );
    }

    let process_manager = ProcessManagerHandle::spawn(workspace_dir.clone(), args.p2pool_bin);
    let state = Arc::new(AppState {
        workspace_dir,
        process_manager: process_manager.clone(),
        http_client: reqwest::Client::new(),
    });

    let router = routes::build_router(state, Some(ui_dir));
    let bind_address = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), args.port);
    let listener = TcpListener::bind(bind_address).await?;
    info!("P2Poolv2 Dev UI listening on http://{bind_address}");

    axum::serve(listener, router)
        .with_graceful_shutdown(async move {
            let _ = tokio::signal::ctrl_c().await;
            info!("Shutting down Dev UI and stopping managed nodes...");
            process_manager.shutdown_all().await;
        })
        .await?;

    Ok(())
}
