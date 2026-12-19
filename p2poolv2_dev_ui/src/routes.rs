// SPDX-FileCopyrightText: 2026 P2Poolv2 Developers (see AUTHORS)
//
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Axum REST and WebSocket routes for the P2Poolv2 Control Center.

use crate::address_helper::{self, DerivedShareAddress};
use crate::config_manager::{
    self, CreateNodeRequest, NodeConfigDetail, NodeConfigSummary, UpdateNodeConfigRequest,
};
use crate::docker_manager::{
    self, BitcoindStatus, MineBlockResult, MinerStatus, UpdateMinerConfigRequest,
};
use crate::error::ControlError;
use crate::process_manager::{LogLine, NodeRuntimeStatus, ProcessManagerHandle};
use crate::sim_manager::{self, SimStatus, StartSwarmRequest};
use crate::telemetry::{self, ClusterOverview};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path as AxumPath, State};
use axum::response::IntoResponse;
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::broadcast::error::RecvError;
use tower_http::cors::{Any, CorsLayer};
use tower_http::services::{ServeDir, ServeFile};

/// Shared application state for Axum handlers.
#[derive(Clone)]
pub struct AppState {
    pub workspace_dir: PathBuf,
    pub process_manager: ProcessManagerHandle,
    pub http_client: reqwest::Client,
}

#[derive(Debug, Serialize)]
struct NodeListEntry {
    #[serde(flatten)]
    summary: NodeConfigSummary,
    status: NodeRuntimeStatus,
    dashboard_url: String,
}

#[derive(Debug, Serialize)]
struct NodeListResponse {
    nodes: Vec<NodeListEntry>,
}

#[derive(Debug, Serialize)]
struct ActionMessage {
    message: String,
}

#[derive(Debug, Deserialize)]
struct EncodeAddressRequest {
    witness_program: String,
    network: String,
}

#[derive(Debug, Serialize)]
struct EncodeAddressResponse {
    share_address: String,
    network: String,
}

#[derive(Debug, Deserialize)]
struct DeriveAddressRequest {
    network: String,
    label: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct MineBlockRequest {
    reward_address: Option<String>,
}

/// Build the Axum router serving `/api/*`, `/ws/*`, and optional static SPA UI.
pub fn build_router(state: Arc<AppState>, ui_dir: Option<PathBuf>) -> Router {
    let api_router = Router::new()
        .route("/api/health", get(health_check))
        .route("/api/nodes", get(list_nodes).post(create_node))
        .route(
            "/api/nodes/{id}/config",
            get(get_node_config).put(save_node_config),
        )
        .route("/api/nodes/{id}", delete(remove_node))
        .route("/api/nodes/{id}/start", post(start_node))
        .route("/api/nodes/{id}/stop", post(stop_node))
        .route("/api/nodes/{id}/restart", post(restart_node))
        .route("/api/cluster/overview", get(cluster_overview))
        .route("/api/bitcoind/status", get(get_bitcoind_status))
        .route("/api/bitcoind/start", post(start_bitcoind))
        .route("/api/bitcoind/stop", post(stop_bitcoind))
        .route("/api/bitcoind/mine-block", post(mine_bitcoind_block))
        .route("/api/miner/status", get(get_miner_status))
        .route("/api/miner/config", put(save_miner_config))
        .route("/api/miner/start", post(start_miner))
        .route("/api/miner/stop", post(stop_miner))
        .route("/api/address/encode", post(encode_address))
        .route("/api/address/derive", post(derive_address))
        .route("/api/sim/status", get(get_sim_status))
        .route("/api/sim/regtest/start", post(start_sim_regtest))
        .route("/api/sim/regtest/stop", post(stop_sim_regtest))
        .route("/api/sim/swarm/start", post(start_sim_swarm))
        .route("/api/sim/swarm/stop", post(stop_sim_swarm))
        .route("/api/sim/metrics", get(get_sim_metrics))
        .route("/ws/logs/node/{id}", get(ws_node_logs))
        .route("/ws/logs/docker/{service}", get(ws_docker_logs))
        .with_state(state);

    let router = match ui_dir {
        Some(dir) if dir.is_dir() => {
            let index_file = dir.join("index.html");
            let serve_dir = ServeDir::new(dir).not_found_service(ServeFile::new(index_file));
            api_router.fallback_service(serve_dir)
        }
        _ => api_router,
    };

    router.layer(
        CorsLayer::new()
            .allow_origin(Any)
            .allow_methods(Any)
            .allow_headers(Any),
    )
}

async fn health_check() -> Json<ActionMessage> {
    Json(ActionMessage {
        message: "ok".to_string(),
    })
}

async fn list_nodes(
    State(state): State<Arc<AppState>>,
) -> Result<Json<NodeListResponse>, ControlError> {
    let configs = config_manager::discover_node_configs(&state.workspace_dir)?;
    let statuses = state.process_manager.all_statuses().await?;

    let mut nodes = Vec::with_capacity(configs.len());
    for summary in configs {
        let status = statuses.get(&summary.id).cloned().unwrap_or_default();
        let dashboard_url = format!(
            "http://{}:{}/dashboard",
            summary.api_hostname, summary.api_port
        );
        nodes.push(NodeListEntry {
            summary,
            status,
            dashboard_url,
        });
    }
    Ok(Json(NodeListResponse { nodes }))
}

async fn get_node_config(
    State(state): State<Arc<AppState>>,
    AxumPath(node_id): AxumPath<String>,
) -> Result<Json<NodeConfigDetail>, ControlError> {
    let detail = config_manager::read_node_config(&state.workspace_dir, &node_id)?;
    Ok(Json(detail))
}

async fn save_node_config(
    State(state): State<Arc<AppState>>,
    AxumPath(node_id): AxumPath<String>,
    Json(request): Json<UpdateNodeConfigRequest>,
) -> Result<Json<NodeConfigDetail>, ControlError> {
    let detail = config_manager::update_node_config(&state.workspace_dir, &node_id, request)?;
    Ok(Json(detail))
}

async fn create_node(
    State(state): State<Arc<AppState>>,
    Json(request): Json<CreateNodeRequest>,
) -> Result<Json<NodeConfigDetail>, ControlError> {
    let detail = config_manager::create_node_config(&state.workspace_dir, request)?;
    Ok(Json(detail))
}

async fn remove_node(
    State(state): State<Arc<AppState>>,
    AxumPath(node_id): AxumPath<String>,
) -> Result<Json<ActionMessage>, ControlError> {
    config_manager::validate_node_id(&node_id)?;
    if state.process_manager.is_running(node_id.clone()).await? {
        return Err(ControlError::Conflict(format!(
            "stop node '{node_id}' before deleting its config"
        )));
    }
    config_manager::delete_node_config(&state.workspace_dir, &node_id)?;
    Ok(Json(ActionMessage {
        message: format!("deleted config for node '{node_id}'"),
    }))
}

async fn start_node(
    State(state): State<Arc<AppState>>,
    AxumPath(node_id): AxumPath<String>,
) -> Result<Json<NodeRuntimeStatus>, ControlError> {
    let config_path = config_manager::config_path_for_id(&state.workspace_dir, &node_id)?;
    if !config_path.is_file() {
        return Err(ControlError::NotFound(format!(
            "node config '{node_id}' not found"
        )));
    }
    let status = state
        .process_manager
        .start_node(node_id, config_path)
        .await?;
    Ok(Json(status))
}

async fn stop_node(
    State(state): State<Arc<AppState>>,
    AxumPath(node_id): AxumPath<String>,
) -> Result<Json<NodeRuntimeStatus>, ControlError> {
    config_manager::validate_node_id(&node_id)?;
    let status = state.process_manager.stop_node(node_id).await?;
    Ok(Json(status))
}

async fn restart_node(
    State(state): State<Arc<AppState>>,
    AxumPath(node_id): AxumPath<String>,
) -> Result<Json<NodeRuntimeStatus>, ControlError> {
    let config_path = config_manager::config_path_for_id(&state.workspace_dir, &node_id)?;
    if !config_path.is_file() {
        return Err(ControlError::NotFound(format!(
            "node config '{node_id}' not found"
        )));
    }
    let status = state
        .process_manager
        .restart_node(node_id, config_path)
        .await?;
    Ok(Json(status))
}

async fn cluster_overview(
    State(state): State<Arc<AppState>>,
) -> Result<Json<ClusterOverview>, ControlError> {
    let configs = config_manager::discover_node_configs(&state.workspace_dir)?;
    let statuses = state.process_manager.all_statuses().await?;
    let overview =
        telemetry::collect_cluster_overview(&state.http_client, &configs, &statuses).await;
    Ok(Json(overview))
}

fn primary_rpc_credentials(state: &AppState) -> (String, String, String, String) {
    let fallback = (
        "http://127.0.0.1:38332".to_string(),
        "p2pool".to_string(),
        "p2pool".to_string(),
        "tb1qyazxde6558qj6z3d9np5e6msmrspwpf6k0qggk".to_string(),
    );
    let Ok(configs) = config_manager::discover_node_configs(&state.workspace_dir) else {
        return fallback;
    };
    let Some(primary) = configs.first() else {
        return fallback;
    };
    let Ok(detail) = config_manager::read_node_config(&state.workspace_dir, &primary.id) else {
        return fallback;
    };
    (
        detail.editable.bitcoinrpc_url,
        detail.editable.bitcoinrpc_username,
        detail.editable.bitcoinrpc_password,
        detail.editable.bootstrap_address,
    )
}

async fn get_bitcoind_status(State(state): State<Arc<AppState>>) -> Json<BitcoindStatus> {
    let (url, user, pass, _) = primary_rpc_credentials(&state);
    let status = docker_manager::bitcoind_status(&state.workspace_dir, &url, &user, &pass).await;
    Json(status)
}

async fn start_bitcoind(
    State(state): State<Arc<AppState>>,
) -> Result<Json<ActionMessage>, ControlError> {
    let message = docker_manager::bitcoind_start(&state.workspace_dir).await?;
    Ok(Json(ActionMessage { message }))
}

async fn stop_bitcoind(
    State(state): State<Arc<AppState>>,
) -> Result<Json<ActionMessage>, ControlError> {
    let message = docker_manager::bitcoind_stop(&state.workspace_dir).await?;
    Ok(Json(ActionMessage { message }))
}

async fn mine_bitcoind_block(
    State(state): State<Arc<AppState>>,
    Json(request): Json<MineBlockRequest>,
) -> Result<Json<MineBlockResult>, ControlError> {
    let (url, user, pass, default_address) = primary_rpc_credentials(&state);
    let reward_address = request
        .reward_address
        .filter(|value| !value.trim().is_empty())
        .unwrap_or(default_address);

    let result = docker_manager::mine_signet_block(
        &state.workspace_dir,
        &reward_address,
        &url,
        &user,
        &pass,
    )
    .await?;
    Ok(Json(result))
}

async fn get_miner_status(
    State(state): State<Arc<AppState>>,
) -> Result<Json<MinerStatus>, ControlError> {
    let status = docker_manager::miner_status(&state.workspace_dir).await?;
    Ok(Json(status))
}

async fn save_miner_config(
    State(state): State<Arc<AppState>>,
    Json(request): Json<UpdateMinerConfigRequest>,
) -> Result<Json<MinerStatus>, ControlError> {
    let status = docker_manager::update_miner_config(&state.workspace_dir, request).await?;
    Ok(Json(status))
}

async fn start_miner(
    State(state): State<Arc<AppState>>,
) -> Result<Json<ActionMessage>, ControlError> {
    let message = docker_manager::miner_start(&state.workspace_dir).await?;
    Ok(Json(ActionMessage { message }))
}

async fn stop_miner(
    State(state): State<Arc<AppState>>,
) -> Result<Json<ActionMessage>, ControlError> {
    let message = docker_manager::miner_stop(&state.workspace_dir).await?;
    Ok(Json(ActionMessage { message }))
}

async fn encode_address(
    Json(request): Json<EncodeAddressRequest>,
) -> Result<Json<EncodeAddressResponse>, ControlError> {
    let share_address =
        address_helper::encode_witness_program(&request.witness_program, &request.network)?;
    Ok(Json(EncodeAddressResponse {
        share_address,
        network: request.network,
    }))
}

async fn derive_address(
    State(state): State<Arc<AppState>>,
    Json(request): Json<DeriveAddressRequest>,
) -> Result<Json<DerivedShareAddress>, ControlError> {
    let label = request.label.as_deref().unwrap_or("p2pool");
    let derived =
        address_helper::derive_from_docker_bitcoind(&state.workspace_dir, &request.network, label)
            .await?;
    Ok(Json(derived))
}

async fn get_sim_status(State(state): State<Arc<AppState>>) -> Json<SimStatus> {
    let status = sim_manager::sim_status(&state.workspace_dir, &state.http_client).await;
    Json(status)
}

async fn start_sim_regtest(
    State(state): State<Arc<AppState>>,
) -> Result<Json<ActionMessage>, ControlError> {
    let message = sim_manager::start_regtest_bitcoind(&state.http_client).await?;
    Ok(Json(ActionMessage { message }))
}

async fn stop_sim_regtest() -> Result<Json<ActionMessage>, ControlError> {
    let message = sim_manager::stop_regtest_bitcoind().await?;
    Ok(Json(ActionMessage { message }))
}

async fn start_sim_swarm(
    State(state): State<Arc<AppState>>,
    Json(request): Json<StartSwarmRequest>,
) -> Result<Json<ActionMessage>, ControlError> {
    let message = sim_manager::start_swarm(&state.workspace_dir, request).await?;
    Ok(Json(ActionMessage { message }))
}

async fn stop_sim_swarm(
    State(state): State<Arc<AppState>>,
) -> Result<Json<ActionMessage>, ControlError> {
    let message = sim_manager::stop_swarm(&state.workspace_dir).await?;
    Ok(Json(ActionMessage { message }))
}

async fn get_sim_metrics(
    State(state): State<Arc<AppState>>,
) -> Result<Json<ActionMessage>, ControlError> {
    let message = sim_manager::collect_sim_metrics(&state.workspace_dir).await?;
    Ok(Json(ActionMessage { message }))
}

async fn ws_node_logs(
    State(state): State<Arc<AppState>>,
    AxumPath(node_id): AxumPath<String>,
    upgrade: WebSocketUpgrade,
) -> Result<impl IntoResponse, ControlError> {
    config_manager::validate_node_id(&node_id)?;
    let subscription = state.process_manager.subscribe_logs(node_id).await?;
    Ok(upgrade.on_upgrade(move |socket| stream_node_logs(socket, subscription)))
}

async fn stream_node_logs(
    mut socket: WebSocket,
    mut subscription: crate::process_manager::LogSubscription,
) {
    for entry in subscription.history {
        let Ok(payload) = serde_json::to_string(&entry) else {
            continue;
        };
        if socket.send(Message::Text(payload.into())).await.is_err() {
            return;
        }
    }

    loop {
        tokio::select! {
            received = subscription.receiver.recv() => {
                match received {
                    Ok(entry) => {
                        let Ok(payload) = serde_json::to_string(&entry) else {
                            continue;
                        };
                        if socket.send(Message::Text(payload.into())).await.is_err() {
                            return;
                        }
                    }
                    Err(RecvError::Lagged(_)) => {}
                    Err(RecvError::Closed) => return,
                }
            }
            incoming = socket.recv() => {
                if incoming.is_none() || matches!(incoming, Some(Ok(Message::Close(_)) | Err(_))) {
                    return;
                }
            }
        }
    }
}

async fn ws_docker_logs(
    State(state): State<Arc<AppState>>,
    AxumPath(service): AxumPath<String>,
    upgrade: WebSocketUpgrade,
) -> Result<impl IntoResponse, ControlError> {
    let validated_service = docker_manager::validate_docker_service(&service)?;
    let compose_file = state
        .workspace_dir
        .join("docker")
        .join("docker-compose.yml");
    Ok(upgrade
        .on_upgrade(move |socket| stream_docker_logs(socket, compose_file, validated_service)))
}

async fn stream_docker_logs(mut socket: WebSocket, compose_file: PathBuf, service: &'static str) {
    let child_result = Command::new("docker")
        .arg("compose")
        .arg("-f")
        .arg(&compose_file)
        .arg("--profile")
        .arg("developer")
        .arg("logs")
        .arg("-f")
        .arg("--tail=100")
        .arg(service)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn();

    let Ok(mut child) = child_result else {
        return;
    };

    let Some(stdout) = child.stdout.take() else {
        let _ = child.kill().await;
        return;
    };
    let mut lines = BufReader::new(stdout).lines();

    loop {
        tokio::select! {
            line_result = lines.next_line() => {
                match line_result {
                    Ok(Some(line)) => {
                        let entry = LogLine {
                            timestamp_ms: now_millis(),
                            stream: service.to_string(),
                            line,
                        };
                        let Ok(payload) = serde_json::to_string(&entry) else {
                            continue;
                        };
                        if socket.send(Message::Text(payload.into())).await.is_err() {
                            break;
                        }
                    }
                    _ => break,
                }
            }
            incoming = socket.recv() => {
                if incoming.is_none() || matches!(incoming, Some(Ok(Message::Close(_)) | Err(_))) {
                    break;
                }
            }
        }
    }

    let _ = child.kill().await;
}

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use http::{Request, StatusCode};
    use http_body_util::BodyExt;
    use tempfile::TempDir;
    use tower::ServiceExt;

    fn test_router(workspace_dir: PathBuf) -> Router {
        let process_manager = ProcessManagerHandle::spawn(workspace_dir.clone(), None);
        let state = Arc::new(AppState {
            workspace_dir,
            process_manager,
            http_client: reqwest::Client::new(),
        });
        build_router(state, None)
    }

    #[tokio::test]
    async fn health_endpoint_returns_ok() {
        let temp_dir = TempDir::new().unwrap();
        let router = test_router(temp_dir.path().to_path_buf());

        let response = router
            .oneshot(
                Request::builder()
                    .uri("/api/health")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn encode_address_endpoint_encodes_valid_key() {
        let temp_dir = TempDir::new().unwrap();
        let router = test_router(temp_dir.path().to_path_buf());

        let body = serde_json::json!({
            "witness_program": "a3ea4c1c5f042ae7fbd086bc7f30e2a08c8b6753c4631db7d4b1fcb3ab941900",
            "network": "signet"
        });
        let response = router
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/address/encode")
                    .header("content-type", "application/json")
                    .body(Body::from(body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let parsed: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert!(
            parsed["share_address"]
                .as_str()
                .unwrap()
                .starts_with("sp2pool1p")
        );
    }

    #[tokio::test]
    async fn node_config_rejects_invalid_id() {
        let temp_dir = TempDir::new().unwrap();
        let router = test_router(temp_dir.path().to_path_buf());

        let response = router
            .oneshot(
                Request::builder()
                    .uri("/api/nodes/..%2Fsecret/config")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }
}
