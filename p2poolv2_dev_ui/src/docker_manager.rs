// SPDX-FileCopyrightText: 2026 P2Poolv2 Developers (see AUTHORS)
//
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Docker orchestration for local `bitcoind` and `mujina_minerd` services.

use crate::address_helper::ensure_miner_wallet_loaded;
use crate::error::ControlError;
use bitcoindrpc::BitcoindRpcClient;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::process::Command;

/// Live status of the local Bitcoin Core node.
#[derive(Debug, Clone, Serialize)]
pub struct BitcoindStatus {
    pub container_running: bool,
    pub rpc_reachable: bool,
    pub chain: Option<String>,
    pub blocks: Option<u64>,
    pub headers: Option<u64>,
    pub initial_block_download: Option<bool>,
    pub version: Option<u64>,
    pub rpc_url: String,
}

/// Output from mining a fresh signet block.
#[derive(Debug, Clone, Serialize)]
pub struct MineBlockResult {
    pub stdout: String,
    pub status: BitcoindStatus,
}

/// Configuration and runtime state for `mujina_minerd`.
#[derive(Debug, Clone, Serialize)]
pub struct MinerStatus {
    pub container_running: bool,
    pub pool_url: String,
    pub pool_user: String,
    pub threads: u32,
    pub duty: u32,
}

/// Request payload for updating `mujina_minerd` settings in `docker/.env`.
#[derive(Debug, Clone, Deserialize)]
pub struct UpdateMinerConfigRequest {
    pub pool_url: String,
    pub pool_user: String,
    pub threads: u32,
    pub duty: u32,
}

fn compose_file_path(workspace_dir: &Path) -> PathBuf {
    workspace_dir.join("docker").join("docker-compose.yml")
}

fn docker_env_path(workspace_dir: &Path) -> PathBuf {
    workspace_dir.join("docker").join(".env")
}

/// Check whether a Docker Compose service container is currently running.
async fn is_service_running(compose_file: &Path, service: &str) -> bool {
    let output = Command::new("docker")
        .arg("compose")
        .arg("-f")
        .arg(compose_file)
        .arg("--profile")
        .arg("developer")
        .arg("ps")
        .arg("--status")
        .arg("running")
        .arg("--services")
        .output()
        .await;

    let Ok(output) = output else {
        return false;
    };
    if !output.status.success() {
        return false;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    stdout.lines().any(|line| line.trim() == service)
}

/// Query Docker container state and Bitcoin Core RPC for `bitcoind`.
pub async fn bitcoind_status(
    workspace_dir: &Path,
    rpc_url: &str,
    rpc_user: &str,
    rpc_pass: &str,
) -> BitcoindStatus {
    let compose_file = compose_file_path(workspace_dir);
    let container_running = is_service_running(&compose_file, "bitcoind").await;

    let http_client = reqwest::Client::new();
    let chain_response = http_client
        .post(rpc_url)
        .basic_auth(rpc_user, Some(rpc_pass))
        .timeout(std::time::Duration::from_secs(2))
        .json(&serde_json::json!({
            "jsonrpc": "1.0",
            "id": "p2poolv2_dev_ui",
            "method": "getblockchaininfo",
            "params": []
        }))
        .send()
        .await;

    let Ok(response) = chain_response else {
        return BitcoindStatus {
            container_running,
            rpc_reachable: false,
            chain: None,
            blocks: None,
            headers: None,
            initial_block_download: None,
            version: None,
            rpc_url: rpc_url.to_string(),
        };
    };

    let Ok(payload) = response.json::<serde_json::Value>().await else {
        return BitcoindStatus {
            container_running,
            rpc_reachable: false,
            chain: None,
            blocks: None,
            headers: None,
            initial_block_download: None,
            version: None,
            rpc_url: rpc_url.to_string(),
        };
    };

    let Some(result) = payload.get("result").filter(|value| !value.is_null()) else {
        return BitcoindStatus {
            container_running,
            rpc_reachable: false,
            chain: None,
            blocks: None,
            headers: None,
            initial_block_download: None,
            version: None,
            rpc_url: rpc_url.to_string(),
        };
    };

    let version = match BitcoindRpcClient::new(rpc_url, rpc_user, rpc_pass) {
        Ok(client) => client
            .getnetworkinfo()
            .await
            .ok()
            .map(|network| network.version),
        Err(_) => None,
    };

    BitcoindStatus {
        container_running,
        rpc_reachable: true,
        chain: result
            .get("chain")
            .and_then(serde_json::Value::as_str)
            .map(ToString::to_string),
        blocks: result.get("blocks").and_then(serde_json::Value::as_u64),
        headers: result.get("headers").and_then(serde_json::Value::as_u64),
        initial_block_download: result
            .get("initialblockdownload")
            .and_then(serde_json::Value::as_bool),
        version,
        rpc_url: rpc_url.to_string(),
    }
}

/// Start the Docker `bitcoind` service.
pub async fn bitcoind_start(workspace_dir: &Path) -> Result<String, ControlError> {
    let compose_file = compose_file_path(workspace_dir);
    ensure_docker_env_exists(workspace_dir)?;
    run_docker_compose(&compose_file, &["up", "-d", "bitcoind"]).await
}

/// Stop the Docker `bitcoind` service.
pub async fn bitcoind_stop(workspace_dir: &Path) -> Result<String, ControlError> {
    let compose_file = compose_file_path(workspace_dir);
    run_docker_compose(&compose_file, &["stop", "bitcoind"]).await
}

/// Mine a single signet block with the current Unix timestamp to clear IBD.
pub async fn mine_signet_block(
    workspace_dir: &Path,
    reward_address: &str,
    rpc_url: &str,
    rpc_user: &str,
    rpc_pass: &str,
) -> Result<MineBlockResult, ControlError> {
    let trimmed_address = reward_address.trim();
    if trimmed_address.is_empty()
        || !trimmed_address
            .chars()
            .all(|character| character.is_ascii_alphanumeric())
    {
        return Err(ControlError::BadRequest(
            "invalid signet reward address".to_string(),
        ));
    }

    let compose_file = compose_file_path(workspace_dir);
    ensure_miner_wallet_loaded(&compose_file).await?;

    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| ControlError::Internal(format!("system clock error: {error}")))?
        .as_secs()
        .to_string();

    let output = Command::new("docker")
        .arg("compose")
        .arg("-f")
        .arg(&compose_file)
        .arg("exec")
        .arg("-T")
        .arg("-e")
        .arg("PYTHONPATH=/usr/local/lib/python3")
        .arg("bitcoind")
        .arg("python3")
        .arg("/usr/local/bin/signet-miner")
        .arg("--cli")
        .arg("bcli -rpcwallet=miner")
        .arg("generate")
        .arg("--grind-cmd")
        .arg("bitcoin-util grind")
        .arg("--address")
        .arg(trimmed_address)
        .arg("--min-nbits")
        .arg("--set-block-time")
        .arg(&now_secs)
        .output()
        .await
        .map_err(|error| ControlError::Internal(format!("failed to invoke docker: {error}")))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        return Err(ControlError::Internal(format!(
            "signet-miner failed: {} {}",
            stdout.trim(),
            stderr.trim()
        )));
    }

    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout).trim(),
        String::from_utf8_lossy(&output.stderr).trim()
    )
    .trim()
    .to_string();

    let status = bitcoind_status(workspace_dir, rpc_url, rpc_user, rpc_pass).await;
    Ok(MineBlockResult {
        stdout: combined,
        status,
    })
}

/// Read `mujina_minerd` status and env configuration from `docker/.env`.
pub async fn miner_status(workspace_dir: &Path) -> Result<MinerStatus, ControlError> {
    let compose_file = compose_file_path(workspace_dir);
    let container_running = is_service_running(&compose_file, "mujina_minerd").await;
    let env_map = read_env_file(&docker_env_path(workspace_dir))?;

    Ok(MinerStatus {
        container_running,
        pool_url: env_map
            .get("MUJINA_POOL_URL")
            .cloned()
            .unwrap_or_else(|| "docker.host.internal:3333".to_string()),
        pool_user: env_map.get("MUJINA_POOL_USER").cloned().unwrap_or_default(),
        threads: env_map
            .get("MUJINA_CPUMINER_THREADS")
            .and_then(|value| value.parse::<u32>().ok())
            .unwrap_or(1),
        duty: env_map
            .get("MUJINA_CPUMINER_DUTY")
            .and_then(|value| value.parse::<u32>().ok())
            .unwrap_or(100),
    })
}

/// Update `mujina_minerd` settings in `docker/.env`.
pub async fn update_miner_config(
    workspace_dir: &Path,
    request: UpdateMinerConfigRequest,
) -> Result<MinerStatus, ControlError> {
    if request.threads == 0 || request.threads > 64 {
        return Err(ControlError::BadRequest(
            "threads must be between 1 and 64".to_string(),
        ));
    }
    if request.duty == 0 || request.duty > 100 {
        return Err(ControlError::BadRequest(
            "duty must be between 1 and 100".to_string(),
        ));
    }
    validate_env_value(&request.pool_url, "pool_url")?;
    validate_env_value(&request.pool_user, "pool_user")?;

    ensure_docker_env_exists(workspace_dir)?;
    let env_path = docker_env_path(workspace_dir);
    let updates = [
        ("MUJINA_POOL_URL", request.pool_url.trim().to_string()),
        ("MUJINA_POOL_USER", request.pool_user.trim().to_string()),
        ("MUJINA_CPUMINER_THREADS", request.threads.to_string()),
        ("MUJINA_CPUMINER_DUTY", request.duty.to_string()),
    ];
    upsert_env_keys(&env_path, &updates)?;

    miner_status(workspace_dir).await
}

/// Start (or recreate with updated env) the `mujina_minerd` container.
pub async fn miner_start(workspace_dir: &Path) -> Result<String, ControlError> {
    let compose_file = compose_file_path(workspace_dir);
    ensure_docker_env_exists(workspace_dir)?;
    run_docker_compose(
        &compose_file,
        &[
            "--profile",
            "developer",
            "up",
            "-d",
            "--no-deps",
            "--force-recreate",
            "mujina_minerd",
        ],
    )
    .await
}

/// Stop the `mujina_minerd` container.
pub async fn miner_stop(workspace_dir: &Path) -> Result<String, ControlError> {
    let compose_file = compose_file_path(workspace_dir);
    run_docker_compose(
        &compose_file,
        &["--profile", "developer", "stop", "mujina_minerd"],
    )
    .await
}

/// Validate a Docker service name allowed for log streaming.
pub fn validate_docker_service(service: &str) -> Result<&'static str, ControlError> {
    match service {
        "bitcoind" => Ok("bitcoind"),
        "mujina_minerd" => Ok("mujina_minerd"),
        _ => Err(ControlError::BadRequest(format!(
            "unsupported docker service '{service}', expected bitcoind or mujina_minerd"
        ))),
    }
}

async fn run_docker_compose(compose_file: &Path, args: &[&str]) -> Result<String, ControlError> {
    let output = Command::new("docker")
        .arg("compose")
        .arg("-f")
        .arg(compose_file)
        .args(args)
        .output()
        .await
        .map_err(|error| ControlError::Internal(format!("failed to invoke docker: {error}")))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(ControlError::Internal(format!(
            "docker compose failed: {}",
            stderr.trim()
        )));
    }

    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout).trim(),
        String::from_utf8_lossy(&output.stderr).trim()
    )
    .trim()
    .to_string();
    Ok(combined)
}

fn ensure_docker_env_exists(workspace_dir: &Path) -> Result<(), ControlError> {
    let env_path = docker_env_path(workspace_dir);
    if env_path.is_file() {
        return Ok(());
    }
    let sample_path = workspace_dir.join("docker").join(".env.sample");
    if sample_path.is_file() {
        fs::copy(&sample_path, &env_path).map_err(|error| {
            ControlError::Internal(format!("failed to copy docker/.env.sample: {error}"))
        })?;
    }
    Ok(())
}

fn read_env_file(path: &Path) -> Result<std::collections::HashMap<String, String>, ControlError> {
    let mut map = std::collections::HashMap::with_capacity(16);
    if !path.is_file() {
        return Ok(map);
    }
    let content = fs::read_to_string(path).map_err(|error| {
        ControlError::Internal(format!("failed to read {}: {error}", path.display()))
    })?;
    for raw_line in content.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some((key, value)) = trimmed.split_once('=') {
            map.insert(key.trim().to_string(), value.trim().to_string());
        }
    }
    Ok(map)
}

fn upsert_env_keys(path: &Path, updates: &[(&str, String)]) -> Result<(), ControlError> {
    let existing = if path.is_file() {
        fs::read_to_string(path).map_err(|error| {
            ControlError::Internal(format!("failed to read {}: {error}", path.display()))
        })?
    } else {
        String::new()
    };

    let mut remaining: std::collections::HashMap<&str, &str> =
        std::collections::HashMap::with_capacity(updates.len());
    for (key, value) in updates {
        remaining.insert(*key, value.as_str());
    }

    let mut output_lines: Vec<String> =
        Vec::with_capacity(existing.lines().count() + updates.len());
    for line in existing.lines() {
        let trimmed = line.trim();
        if !trimmed.is_empty()
            && !trimmed.starts_with('#')
            && let Some((key, _)) = trimmed.split_once('=')
            && let Some(new_value) = remaining.remove(key.trim())
        {
            output_lines.push(format!("{}={new_value}", key.trim()));
            continue;
        }
        output_lines.push(line.to_string());
    }

    for (key, value) in updates {
        if remaining.contains_key(*key) {
            output_lines.push(format!("{key}={value}"));
        }
    }

    let mut rendered = output_lines.join("\n");
    rendered.push('\n');
    fs::write(path, rendered).map_err(|error| {
        ControlError::Internal(format!("failed to write {}: {error}", path.display()))
    })
}

fn validate_env_value(value: &str, field_name: &str) -> Result<(), ControlError> {
    if value.contains('\n') || value.contains('\r') {
        return Err(ControlError::BadRequest(format!(
            "{field_name} must not contain newlines"
        )));
    }
    Ok(())
}
