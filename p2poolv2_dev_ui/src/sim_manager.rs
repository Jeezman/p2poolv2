// SPDX-FileCopyrightText: 2026 P2Poolv2 Developers (see AUTHORS)
//
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Orchestration for the no-PoW `p2poolv2_sim` multi-node simulator and its
//! isolated Docker regtest `bitcoind` container.

use crate::error::ControlError;
use futures::future::join_all;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::path::Path;
use std::time::Duration;
use tokio::process::Command;

/// Docker container name for the isolated regtest bitcoind used by the sim.
const REGTEST_CONTAINER_NAME: &str = "p2poolv2-sim-regtest-bitcoind";
/// Regtest RPC port (matches `run-swarm.sh` default).
const REGTEST_RPC_PORT: u16 = 19443;
/// Regtest ZMQ port (distinct from signet's 28332 to avoid collisions).
const REGTEST_ZMQ_PORT: u16 = 28333;
/// Default sim run directory used by `run-swarm.sh` / `stop-swarm.sh`.
const SIM_RUN_DIR: &str = "/tmp/p2pool-sim";
/// First API port assigned by `run-swarm.sh`.
const SIM_BASE_API_PORT: u16 = 7600;
/// RPC credentials for regtest bitcoind.
const REGTEST_RPC_USER: &str = "p2pool";
const REGTEST_RPC_PASS: &str = "p2pool";
/// Probe timeout for each sim node's HTTP API.
const SIM_PROBE_TIMEOUT: Duration = Duration::from_secs(2);

/// Status of a single simulated node in the running swarm.
#[derive(Debug, Clone, Serialize)]
pub struct SimNodeStatus {
    pub index: u16,
    pub api_url: String,
    pub dashboard_url: String,
    pub reachable: bool,
    pub tip_height: Option<u64>,
    pub peer_count: usize,
    pub found_blocks: usize,
}

/// Overall simulator status returned by `GET /api/sim/status`.
#[derive(Debug, Clone, Serialize)]
pub struct SimStatus {
    pub binary_built: bool,
    pub regtest_container_running: bool,
    pub regtest_rpc_reachable: bool,
    pub regtest_blocks: Option<u64>,
    pub swarm_running: bool,
    pub nodes: Vec<SimNodeStatus>,
}

/// Parameters for launching a simulated swarm.
#[derive(Debug, Clone, Deserialize)]
pub struct StartSwarmRequest {
    pub node_count: u16,
    pub ideal_block_time: u16,
    pub shares_per_block: u32,
    pub latency_ms: u32,
    pub dial_fanout: u16,
}

/// Inspect binary availability, regtest `bitcoind` status, and live sim nodes.
pub async fn sim_status(workspace_dir: &Path, http_client: &reqwest::Client) -> SimStatus {
    let binary_built = workspace_dir
        .join("target")
        .join("release")
        .join("p2poolv2_sim")
        .is_file();

    let regtest_container_running = is_regtest_container_running().await;
    let (regtest_rpc_reachable, regtest_blocks) = probe_regtest_rpc(http_client).await;

    let node_count = count_swarm_pids();
    let futures: Vec<_> = (0..node_count)
        .map(|index| probe_sim_node(http_client, index))
        .collect();
    let nodes = join_all(futures).await;
    let swarm_running = nodes.iter().any(|node| node.reachable);

    SimStatus {
        binary_built,
        regtest_container_running,
        regtest_rpc_reachable,
        regtest_blocks,
        swarm_running,
        nodes,
    }
}

/// Start the isolated Docker regtest `bitcoind` container, create the `p2pool`
/// wallet, and mine 101 initial blocks so coinbases are spendable.
pub async fn start_regtest_bitcoind(http_client: &reqwest::Client) -> Result<String, ControlError> {
    if !is_regtest_container_running().await {
        let output = Command::new("docker")
            .arg("run")
            .arg("-d")
            .arg("--rm")
            .arg("--name")
            .arg(REGTEST_CONTAINER_NAME)
            .arg("-p")
            .arg(format!("{REGTEST_RPC_PORT}:{REGTEST_RPC_PORT}"))
            .arg("-p")
            .arg(format!("{REGTEST_ZMQ_PORT}:{REGTEST_ZMQ_PORT}"))
            .arg("p2poolv2/bitcoind:v30.2")
            .arg("-regtest")
            .arg("-server=1")
            .arg(format!("-rpcuser={REGTEST_RPC_USER}"))
            .arg(format!("-rpcpassword={REGTEST_RPC_PASS}"))
            .arg(format!("-rpcport={REGTEST_RPC_PORT}"))
            .arg("-rpcbind=0.0.0.0")
            .arg("-rpcallowip=0.0.0.0/0")
            .arg(format!("-zmqpubhashblock=tcp://0.0.0.0:{REGTEST_ZMQ_PORT}"))
            .arg("-blockreservedweight=104000")
            .arg("-fallbackfee=0.0001")
            .output()
            .await
            .map_err(|error| ControlError::Internal(format!("failed to invoke docker: {error}")))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(ControlError::Internal(format!(
                "failed to start regtest bitcoind: {}",
                stderr.trim()
            )));
        }
    }

    wait_for_regtest_rpc(http_client).await?;

    let _ = run_regtest_cli(&["createwallet", "p2pool"]).await;
    let (_, current_blocks) = probe_regtest_rpc(http_client).await;
    if current_blocks.unwrap_or(0) < 101 {
        let address = run_regtest_cli(&["getnewaddress"])
            .await?
            .trim()
            .to_string();
        let blocks_needed = (101_u64.saturating_sub(current_blocks.unwrap_or(0))).to_string();
        let _ = run_regtest_cli(&["generatetoaddress", &blocks_needed, &address]).await?;
    }

    Ok("regtest bitcoind started and primed to 101+ blocks".to_string())
}

/// Stop the isolated regtest `bitcoind` container.
pub async fn stop_regtest_bitcoind() -> Result<String, ControlError> {
    if !is_regtest_container_running().await {
        return Ok("regtest bitcoind is already stopped".to_string());
    }
    let output = Command::new("docker")
        .arg("stop")
        .arg(REGTEST_CONTAINER_NAME)
        .output()
        .await
        .map_err(|error| ControlError::Internal(format!("failed to invoke docker: {error}")))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(ControlError::Internal(format!(
            "failed to stop regtest bitcoind: {}",
            stderr.trim()
        )));
    }
    Ok("regtest bitcoind stopped".to_string())
}

/// Launch a simulated swarm via `load-tests/sim/run-swarm.sh`.
pub async fn start_swarm(
    workspace_dir: &Path,
    request: StartSwarmRequest,
) -> Result<String, ControlError> {
    validate_swarm_request(&request)?;

    let binary_path = workspace_dir
        .join("target")
        .join("release")
        .join("p2poolv2_sim");
    if !binary_path.is_file() {
        return Err(ControlError::NotFound(
            "target/release/p2poolv2_sim not found. Build it first with: cargo build --release -p p2poolv2_sim --features sim".to_string(),
        ));
    }

    let script = workspace_dir
        .join("load-tests")
        .join("sim")
        .join("run-swarm.sh");
    let static_dir = workspace_dir.join("p2poolv2_api").join("static");

    let output = Command::new(&script)
        .arg(request.node_count.to_string())
        .current_dir(workspace_dir)
        .env("RUN_DIR", SIM_RUN_DIR)
        .env("RPC_URL", format!("http://127.0.0.1:{REGTEST_RPC_PORT}"))
        .env("RPC_USER", REGTEST_RPC_USER)
        .env("RPC_PASS", REGTEST_RPC_PASS)
        .env("ZMQ", format!("tcp://127.0.0.1:{REGTEST_ZMQ_PORT}"))
        .env("IDEAL_BLOCK_TIME", request.ideal_block_time.to_string())
        .env("SHARES_PER_BLOCK", request.shares_per_block.to_string())
        .env("LATENCY_MS", request.latency_ms.to_string())
        .env("DIAL_FANOUT", request.dial_fanout.to_string())
        .env("P2POOL_STATIC_DIR", &static_dir)
        .output()
        .await
        .map_err(|error| {
            ControlError::Internal(format!("failed to execute run-swarm.sh: {error}"))
        })?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        return Err(ControlError::Internal(format!(
            "run-swarm.sh failed: {} {}",
            stdout.trim(),
            stderr.trim()
        )));
    }

    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// Stop the running simulated swarm via `load-tests/sim/stop-swarm.sh`.
pub async fn stop_swarm(workspace_dir: &Path) -> Result<String, ControlError> {
    let script = workspace_dir
        .join("load-tests")
        .join("sim")
        .join("stop-swarm.sh");

    let output = Command::new(&script)
        .current_dir(workspace_dir)
        .env("RUN_DIR", SIM_RUN_DIR)
        .output()
        .await
        .map_err(|error| {
            ControlError::Internal(format!("failed to execute stop-swarm.sh: {error}"))
        })?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(ControlError::Internal(format!(
            "stop-swarm.sh failed: {}",
            stderr.trim()
        )));
    }

    let pids_path = Path::new(SIM_RUN_DIR).join("pids.txt");
    let _ = fs::remove_file(pids_path);

    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// Collect text summary output from `load-tests/sim/metrics.sh`.
pub async fn collect_sim_metrics(workspace_dir: &Path) -> Result<String, ControlError> {
    let script = workspace_dir
        .join("load-tests")
        .join("sim")
        .join("metrics.sh");

    let output = Command::new(&script)
        .current_dir(workspace_dir)
        .env("RUN_DIR", SIM_RUN_DIR)
        .output()
        .await
        .map_err(|error| {
            ControlError::Internal(format!("failed to execute metrics.sh: {error}"))
        })?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(ControlError::Internal(format!(
            "metrics.sh failed: {}",
            stderr.trim()
        )));
    }

    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

fn validate_swarm_request(request: &StartSwarmRequest) -> Result<(), ControlError> {
    if request.node_count == 0 || request.node_count > 20 {
        return Err(ControlError::BadRequest(
            "node_count must be between 1 and 20".to_string(),
        ));
    }
    if request.ideal_block_time == 0 || request.ideal_block_time > 60 {
        return Err(ControlError::BadRequest(
            "ideal_block_time must be between 1 and 60 seconds".to_string(),
        ));
    }
    if request.shares_per_block < 5 || request.shares_per_block > 100_000 {
        return Err(ControlError::BadRequest(
            "shares_per_block must be between 5 and 100000".to_string(),
        ));
    }
    if request.latency_ms > 5_000 {
        return Err(ControlError::BadRequest(
            "latency_ms must be 5000 or less".to_string(),
        ));
    }
    if request.dial_fanout == 0 || request.dial_fanout > 10 {
        return Err(ControlError::BadRequest(
            "dial_fanout must be between 1 and 10".to_string(),
        ));
    }
    Ok(())
}

async fn is_regtest_container_running() -> bool {
    let output = Command::new("docker")
        .arg("ps")
        .arg("--filter")
        .arg(format!("name=^{REGTEST_CONTAINER_NAME}$"))
        .arg("--format")
        .arg("{{.Names}}")
        .output()
        .await;

    let Ok(output) = output else {
        return false;
    };
    if !output.status.success() {
        return false;
    }
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .any(|line| line.trim() == REGTEST_CONTAINER_NAME)
}

async fn probe_regtest_rpc(http_client: &reqwest::Client) -> (bool, Option<u64>) {
    let rpc_url = format!("http://127.0.0.1:{REGTEST_RPC_PORT}");
    let response = http_client
        .post(&rpc_url)
        .basic_auth(REGTEST_RPC_USER, Some(REGTEST_RPC_PASS))
        .timeout(SIM_PROBE_TIMEOUT)
        .json(&serde_json::json!({
            "jsonrpc": "1.0",
            "id": "sim",
            "method": "getblockchaininfo",
            "params": []
        }))
        .send()
        .await;

    let Ok(response) = response else {
        return (false, None);
    };
    let Ok(payload) = response.json::<Value>().await else {
        return (false, None);
    };
    let Some(result) = payload.get("result").filter(|value| !value.is_null()) else {
        return (false, None);
    };
    let blocks = result.get("blocks").and_then(Value::as_u64);
    (true, blocks)
}

async fn wait_for_regtest_rpc(http_client: &reqwest::Client) -> Result<(), ControlError> {
    for _ in 0..20 {
        let (reachable, _) = probe_regtest_rpc(http_client).await;
        if reachable {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    Err(ControlError::Internal(
        "timed out waiting for regtest bitcoind RPC".to_string(),
    ))
}

async fn run_regtest_cli(args: &[&str]) -> Result<String, ControlError> {
    let output = Command::new("docker")
        .arg("exec")
        .arg(REGTEST_CONTAINER_NAME)
        .arg("bitcoin-cli")
        .arg("-regtest")
        .arg(format!("-rpcport={REGTEST_RPC_PORT}"))
        .arg(format!("-rpcuser={REGTEST_RPC_USER}"))
        .arg(format!("-rpcpassword={REGTEST_RPC_PASS}"))
        .args(args)
        .output()
        .await
        .map_err(|error| {
            ControlError::Internal(format!("failed to invoke docker exec: {error}"))
        })?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(ControlError::Internal(format!(
            "regtest bitcoin-cli failed: {}",
            stderr.trim()
        )));
    }
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

fn count_swarm_pids() -> u16 {
    let pids_path = Path::new(SIM_RUN_DIR).join("pids.txt");
    let Ok(content) = fs::read_to_string(pids_path) else {
        return 0;
    };
    let count = content
        .lines()
        .filter(|line| !line.trim().is_empty())
        .count();
    u16::try_from(count).unwrap_or(0)
}

async fn probe_sim_node(http_client: &reqwest::Client, index: u16) -> SimNodeStatus {
    let port = SIM_BASE_API_PORT.saturating_add(index);
    let api_url = format!("http://127.0.0.1:{port}");
    let dashboard_url = format!("{api_url}/dashboard");

    let chain_url = format!("{api_url}/chain_info");
    let chain_info = fetch_json(http_client, &chain_url).await;
    let reachable = chain_info.is_some();

    let tip_height = chain_info
        .as_ref()
        .and_then(|value| value.get("chain_tip_height"))
        .and_then(Value::as_u64);

    let (peer_count, found_blocks) = if reachable {
        let peers_url = format!("{api_url}/peers");
        let blocks_url = format!("{api_url}/found_blocks");
        let (peers, blocks) = tokio::join!(
            fetch_json(http_client, &peers_url),
            fetch_json(http_client, &blocks_url),
        );
        let peer_count = peers
            .as_ref()
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or(0);
        let found_blocks = blocks.as_ref().map(extract_found_blocks_count).unwrap_or(0);
        (peer_count, found_blocks)
    } else {
        (0, 0)
    };

    SimNodeStatus {
        index,
        api_url,
        dashboard_url,
        reachable,
        tip_height,
        peer_count,
        found_blocks,
    }
}

fn extract_found_blocks_count(value: &Value) -> usize {
    value
        .get("total")
        .and_then(Value::as_u64)
        .and_then(|count| usize::try_from(count).ok())
        .or_else(|| {
            value
                .get("found_blocks")
                .and_then(Value::as_array)
                .map(Vec::len)
        })
        .or_else(|| value.as_array().map(Vec::len))
        .unwrap_or(0)
}

async fn fetch_json(http_client: &reqwest::Client, url: &str) -> Option<Value> {
    let response = http_client
        .get(url)
        .timeout(SIM_PROBE_TIMEOUT)
        .send()
        .await
        .ok()?;
    if !response.status().is_success() {
        return None;
    }
    response.json::<Value>().await.ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_reasonable_swarm_request() {
        let request = StartSwarmRequest {
            node_count: 5,
            ideal_block_time: 1,
            shares_per_block: 20,
            latency_ms: 50,
            dial_fanout: 3,
        };
        assert!(validate_swarm_request(&request).is_ok());
    }

    #[test]
    fn rejects_zero_node_count() {
        let request = StartSwarmRequest {
            node_count: 0,
            ideal_block_time: 1,
            shares_per_block: 20,
            latency_ms: 0,
            dial_fanout: 3,
        };
        assert!(validate_swarm_request(&request).is_err());
    }

    #[test]
    fn rejects_excessive_node_count() {
        let request = StartSwarmRequest {
            node_count: 25,
            ideal_block_time: 1,
            shares_per_block: 20,
            latency_ms: 0,
            dial_fanout: 3,
        };
        assert!(validate_swarm_request(&request).is_err());
    }

    #[test]
    fn extracts_found_blocks_total_from_api_object() {
        let response = serde_json::json!({
            "network": "regtest",
            "total": 4,
            "total_capped": false,
            "found_blocks": []
        });
        assert_eq!(extract_found_blocks_count(&response), 4);
    }
}
