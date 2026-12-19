// SPDX-FileCopyrightText: 2026 P2Poolv2 Developers (see AUTHORS)
//
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Live telemetry aggregation across all running P2Poolv2 nodes.

use crate::config_manager::NodeConfigSummary;
use crate::process_manager::NodeRuntimeStatus;
use futures::future::join_all;
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
use std::time::Duration;

/// Timeout for each individual node HTTP probe.
const NODE_PROBE_TIMEOUT: Duration = Duration::from_secs(2);

/// Combined live telemetry snapshot for a single node.
#[derive(Debug, Clone, Serialize)]
pub struct NodeTelemetry {
    pub id: String,
    pub filename: String,
    pub api_url: String,
    pub dashboard_url: String,
    pub listen_address: String,
    pub stratum_port: u16,
    pub network: String,
    pub process_status: NodeRuntimeStatus,
    pub reachable: bool,
    pub chain_info: Option<Value>,
    pub peers: Option<Value>,
    pub recent_shares: Option<Value>,
    pub found_blocks: Option<Value>,
}

/// Cluster-wide live telemetry response.
#[derive(Debug, Clone, Serialize)]
pub struct ClusterOverview {
    pub nodes: Vec<NodeTelemetry>,
}

/// Probe all configured nodes concurrently and assemble a `ClusterOverview`.
pub async fn collect_cluster_overview(
    http_client: &reqwest::Client,
    configs: &[NodeConfigSummary],
    statuses: &HashMap<String, NodeRuntimeStatus>,
) -> ClusterOverview {
    let futures: Vec<_> = configs
        .iter()
        .map(|summary| {
            let status = statuses.get(&summary.id).cloned().unwrap_or_default();
            probe_node(http_client, summary, status)
        })
        .collect();

    let nodes = join_all(futures).await;
    ClusterOverview { nodes }
}

async fn probe_node(
    http_client: &reqwest::Client,
    summary: &NodeConfigSummary,
    process_status: NodeRuntimeStatus,
) -> NodeTelemetry {
    let api_url = format!("http://{}:{}", summary.api_hostname, summary.api_port);
    let dashboard_url = format!("{api_url}/dashboard");

    let chain_info = fetch_json(http_client, &format!("{api_url}/chain_info")).await;
    let reachable = chain_info.is_some();

    let (peers, recent_shares, found_blocks) = if reachable {
        let peers_url = format!("{api_url}/peers");
        let shares_url = format!("{api_url}/shares?num=10");
        let blocks_url = format!("{api_url}/found_blocks");
        let peers_future = fetch_json(http_client, &peers_url);
        let shares_future = fetch_json(http_client, &shares_url);
        let blocks_future = fetch_json(http_client, &blocks_url);
        tokio::join!(peers_future, shares_future, blocks_future)
    } else {
        (None, None, None)
    };

    NodeTelemetry {
        id: summary.id.clone(),
        filename: summary.filename.clone(),
        api_url,
        dashboard_url,
        listen_address: summary.listen_address.clone(),
        stratum_port: summary.stratum_port,
        network: summary.network.clone(),
        process_status,
        reachable,
        chain_info,
        peers,
        recent_shares,
        found_blocks,
    }
}

async fn fetch_json(http_client: &reqwest::Client, url: &str) -> Option<Value> {
    let response = http_client
        .get(url)
        .timeout(NODE_PROBE_TIMEOUT)
        .send()
        .await
        .ok()?;
    if !response.status().is_success() {
        return None;
    }
    response.json::<Value>().await.ok()
}
