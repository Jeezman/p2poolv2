// SPDX-FileCopyrightText: 2026 P2Poolv2 Developers (see AUTHORS)
//
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Discovery, comment-preserving editing, validation, and creation of
//! P2Poolv2 TOML configuration files.

use crate::error::ControlError;
use p2poolv2_config::Config;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use tempfile::Builder;
use toml_edit::{Array, DocumentMut, Item, Table, Value as TomlValue};

/// Base ports used when allocating a new node configuration.
const DEFAULT_P2P_PORT: u16 = 6884;
const DEFAULT_STRATUM_PORT: u16 = 3333;
const DEFAULT_API_PORT: u16 = 46884;
const DEFAULT_ELECTRUM_PORT: u16 = 50001;

/// Summary of a discovered node configuration file.
#[derive(Debug, Clone, Serialize)]
pub struct NodeConfigSummary {
    pub id: String,
    pub filename: String,
    pub path: String,
    pub is_primary: bool,
    pub listen_address: String,
    pub p2p_port: Option<u16>,
    pub dial_peers: Vec<String>,
    pub store_path: String,
    pub stratum_port: u16,
    pub start_difficulty: u64,
    pub minimum_difficulty: u64,
    pub wait_for_chain_sync: bool,
    pub miner_address: Option<String>,
    pub network: String,
    pub bitcoinrpc_url: String,
    pub api_hostname: String,
    pub api_port: u16,
    pub electrum_enabled: bool,
    pub electrum_port: u16,
    pub log_file: Option<String>,
    pub stats_dir: Option<String>,
    pub warnings: Vec<String>,
}

/// Editable fields for a node configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EditableNodeConfig {
    pub listen_address: String,
    pub dial_peers: Vec<String>,
    pub store_path: String,
    pub stratum_hostname: String,
    pub stratum_port: u16,
    pub start_difficulty: u64,
    pub minimum_difficulty: u64,
    pub wait_for_chain_sync: bool,
    pub miner_address: Option<String>,
    pub bootstrap_address: String,
    pub solo_address: Option<String>,
    pub network: String,
    pub zmqpubhashblock: String,
    pub pool_signature: Option<String>,
    pub bitcoinrpc_url: String,
    pub bitcoinrpc_username: String,
    pub bitcoinrpc_password: String,
    pub api_hostname: String,
    pub api_port: u16,
    pub electrum_enabled: bool,
    pub electrum_hostname: String,
    pub electrum_port: u16,
    pub log_file: Option<String>,
    pub log_level: String,
    pub stats_dir: Option<String>,
}

/// Full response for reading a single node config.
#[derive(Debug, Clone, Serialize)]
pub struct NodeConfigDetail {
    pub summary: NodeConfigSummary,
    pub editable: EditableNodeConfig,
    pub raw_toml: String,
}

/// Request payload for updating a node config (either structured fields or raw
/// TOML text).
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum UpdateNodeConfigRequest {
    Structured { config: Box<EditableNodeConfig> },
    Raw { raw_toml: String },
}

/// Request payload for creating a new node config.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct CreateNodeRequest {
    /// Optional custom id (defaults to `node<N>`).
    pub id: Option<String>,
    /// Optional source node id to clone from (defaults to primary node).
    pub clone_from: Option<String>,
}

/// Validate a node id so it can never escape the workspace directory.
pub fn validate_node_id(node_id: &str) -> Result<(), ControlError> {
    if node_id.is_empty() {
        return Err(ControlError::BadRequest(
            "node id must not be empty".to_string(),
        ));
    }
    let valid = node_id
        .chars()
        .all(|character| character.is_ascii_alphanumeric() || character == '-' || character == '_');
    if !valid {
        return Err(ControlError::BadRequest(
            "node id must contain only ASCII letters, digits, '-' or '_'".to_string(),
        ));
    }
    Ok(())
}

/// Resolve a node id to its config file path inside `workspace_dir`.
pub fn config_path_for_id(workspace_dir: &Path, node_id: &str) -> Result<PathBuf, ControlError> {
    validate_node_id(node_id)?;
    let filename = if node_id == "default" {
        "config.toml".to_string()
    } else {
        format!("config-{node_id}.toml")
    };
    Ok(workspace_dir.join(filename))
}

/// Extract a node id from a config filename, returning `None` for non-managed
/// files such as `config.sample.toml` or `config-docker.sample.toml`.
fn node_id_from_filename(filename: &str) -> Option<String> {
    if filename.ends_with(".sample.toml") {
        return None;
    }
    if filename == "config.toml" {
        return Some("default".to_string());
    }
    let stem = filename.strip_prefix("config-")?.strip_suffix(".toml")?;
    if stem.is_empty() || validate_node_id(stem).is_err() {
        return None;
    }
    Some(stem.to_string())
}

/// Discover all managed node config files in `workspace_dir`, sorted with the
/// primary node (`dev` or `default`) first, and annotate any port/store
/// collisions across nodes.
pub fn discover_node_configs(workspace_dir: &Path) -> Result<Vec<NodeConfigSummary>, ControlError> {
    let entries = fs::read_dir(workspace_dir).map_err(|error| {
        ControlError::Internal(format!(
            "failed to read workspace directory {}: {error}",
            workspace_dir.display()
        ))
    })?;

    let mut discovered: Vec<(String, String, PathBuf)> = Vec::with_capacity(8);
    for entry_result in entries {
        let entry = entry_result.map_err(|error| {
            ControlError::Internal(format!("failed to read dir entry: {error}"))
        })?;
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(filename) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if let Some(node_id) = node_id_from_filename(filename) {
            discovered.push((node_id, filename.to_string(), path));
        }
    }

    discovered.sort_by(|left, right| {
        let left_rank = sort_rank(&left.0);
        let right_rank = sort_rank(&right.0);
        left_rank
            .cmp(&right_rank)
            .then_with(|| left.0.cmp(&right.0))
    });

    let primary_id = discovered
        .first()
        .map(|entry| entry.0.clone())
        .unwrap_or_default();

    let mut summaries = Vec::with_capacity(discovered.len());
    for (node_id, filename, path) in discovered {
        let raw_toml = fs::read_to_string(&path).map_err(|error| {
            ControlError::Internal(format!("failed to read {}: {error}", path.display()))
        })?;
        let document = raw_toml.parse::<DocumentMut>().map_err(|error| {
            ControlError::Internal(format!("failed to parse {}: {error}", path.display()))
        })?;
        let editable = extract_editable_config(&document);
        let p2p_port = extract_port_from_multiaddr(&editable.listen_address);
        summaries.push(NodeConfigSummary {
            is_primary: node_id == primary_id,
            id: node_id,
            filename,
            path: path.display().to_string(),
            listen_address: editable.listen_address,
            p2p_port,
            dial_peers: editable.dial_peers,
            store_path: editable.store_path,
            stratum_port: editable.stratum_port,
            start_difficulty: editable.start_difficulty,
            minimum_difficulty: editable.minimum_difficulty,
            wait_for_chain_sync: editable.wait_for_chain_sync,
            miner_address: editable.miner_address,
            network: editable.network,
            bitcoinrpc_url: editable.bitcoinrpc_url,
            api_hostname: editable.api_hostname,
            api_port: editable.api_port,
            electrum_enabled: editable.electrum_enabled,
            electrum_port: editable.electrum_port,
            log_file: editable.log_file,
            stats_dir: editable.stats_dir,
            warnings: Vec::new(),
        });
    }

    annotate_collisions(&mut summaries);
    Ok(summaries)
}

fn sort_rank(node_id: &str) -> u8 {
    match node_id {
        "dev" => 0,
        "default" => 1,
        _ => 2,
    }
}

/// Read full config detail for a single node id.
pub fn read_node_config(
    workspace_dir: &Path,
    node_id: &str,
) -> Result<NodeConfigDetail, ControlError> {
    validate_node_id(node_id)?;
    let summaries = discover_node_configs(workspace_dir)?;
    let summary = summaries
        .into_iter()
        .find(|item| item.id == node_id)
        .ok_or_else(|| ControlError::NotFound(format!("node config '{node_id}' not found")))?;

    let path = config_path_for_id(workspace_dir, node_id)?;
    let raw_toml = fs::read_to_string(&path).map_err(|error| {
        ControlError::Internal(format!("failed to read {}: {error}", path.display()))
    })?;
    let document = raw_toml.parse::<DocumentMut>().map_err(|error| {
        ControlError::Internal(format!("failed to parse {}: {error}", path.display()))
    })?;
    let editable = extract_editable_config(&document);

    Ok(NodeConfigDetail {
        summary,
        editable,
        raw_toml,
    })
}

/// Validate and save updates to an existing node config file.
pub fn update_node_config(
    workspace_dir: &Path,
    node_id: &str,
    request: UpdateNodeConfigRequest,
) -> Result<NodeConfigDetail, ControlError> {
    let path = config_path_for_id(workspace_dir, node_id)?;
    if !path.is_file() {
        return Err(ControlError::NotFound(format!(
            "node config '{node_id}' does not exist"
        )));
    }

    let next_toml = match request {
        UpdateNodeConfigRequest::Raw { raw_toml } => raw_toml,
        UpdateNodeConfigRequest::Structured { config } => {
            let existing = fs::read_to_string(&path).map_err(|error| {
                ControlError::Internal(format!("failed to read {}: {error}", path.display()))
            })?;
            let mut document = existing.parse::<DocumentMut>().map_err(|error| {
                ControlError::Internal(format!("failed to parse {}: {error}", path.display()))
            })?;
            apply_editable_config(&mut document, &config);
            document.to_string()
        }
    };

    validate_toml_with_p2pool_config(&next_toml)?;
    write_toml_file(&path, &next_toml)?;
    read_node_config(workspace_dir, node_id)
}

/// Create a new node config cloned from an existing node (or
/// `config.sample.toml`) with automatically assigned non-colliding ports,
/// store path, log paths, and `dial_peers` pointing at the primary node.
pub fn create_node_config(
    workspace_dir: &Path,
    request: CreateNodeRequest,
) -> Result<NodeConfigDetail, ControlError> {
    let existing = discover_node_configs(workspace_dir)?;
    let node_id = match request.id {
        Some(custom_id) => {
            validate_node_id(&custom_id)?;
            let candidate_path = config_path_for_id(workspace_dir, &custom_id)?;
            if candidate_path.exists() {
                return Err(ControlError::Conflict(format!(
                    "node config '{custom_id}' already exists"
                )));
            }
            custom_id
        }
        None => next_node_id(workspace_dir, &existing),
    };

    let source_path = match request.clone_from {
        Some(source_id) => {
            let path = config_path_for_id(workspace_dir, &source_id)?;
            if !path.is_file() {
                return Err(ControlError::NotFound(format!(
                    "source node config '{source_id}' not found"
                )));
            }
            path
        }
        None => existing
            .first()
            .map(|first| PathBuf::from(&first.path))
            .unwrap_or_else(|| workspace_dir.join("config.sample.toml")),
    };

    let source_toml = fs::read_to_string(&source_path).map_err(|error| {
        ControlError::Internal(format!(
            "failed to read template {}: {error}",
            source_path.display()
        ))
    })?;
    let mut document = source_toml.parse::<DocumentMut>().map_err(|error| {
        ControlError::Internal(format!(
            "failed to parse template {}: {error}",
            source_path.display()
        ))
    })?;

    let mut editable = extract_editable_config(&document);

    let used_p2p: HashSet<u16> = existing.iter().filter_map(|item| item.p2p_port).collect();
    let used_stratum: HashSet<u16> = existing.iter().map(|item| item.stratum_port).collect();
    let used_api: HashSet<u16> = existing.iter().map(|item| item.api_port).collect();
    let used_electrum: HashSet<u16> = existing.iter().map(|item| item.electrum_port).collect();

    let next_p2p = next_available_port(DEFAULT_P2P_PORT, &used_p2p);
    let next_stratum = next_available_port(DEFAULT_STRATUM_PORT, &used_stratum);
    let next_api = next_available_port(DEFAULT_API_PORT, &used_api);
    let next_electrum = next_available_port(DEFAULT_ELECTRUM_PORT, &used_electrum);

    editable.listen_address = format!("/ip4/127.0.0.1/tcp/{next_p2p}");
    editable.dial_peers = existing
        .first()
        .map(|primary| vec![primary.listen_address.clone()])
        .unwrap_or_default();
    editable.store_path = format!("./store-{node_id}.db");
    editable.stratum_port = next_stratum;
    editable.wait_for_chain_sync = false;
    editable.api_port = next_api;
    editable.electrum_port = next_electrum;
    editable.log_file = Some(format!("./logs/p2pool-{node_id}.log"));
    editable.stats_dir = Some(format!("./logs/stats-{node_id}"));

    apply_editable_config(&mut document, &editable);
    let rendered = document.to_string();
    validate_toml_with_p2pool_config(&rendered)?;

    let target_path = config_path_for_id(workspace_dir, &node_id)?;
    write_toml_file(&target_path, &rendered)?;
    read_node_config(workspace_dir, &node_id)
}

/// Delete a secondary node config file. Refuses to delete the primary config.
pub fn delete_node_config(workspace_dir: &Path, node_id: &str) -> Result<(), ControlError> {
    let summaries = discover_node_configs(workspace_dir)?;
    let target = summaries
        .iter()
        .find(|item| item.id == node_id)
        .ok_or_else(|| ControlError::NotFound(format!("node config '{node_id}' not found")))?;

    if target.is_primary {
        return Err(ControlError::Conflict(
            "cannot delete the primary node configuration".to_string(),
        ));
    }

    let path = config_path_for_id(workspace_dir, node_id)?;
    fs::remove_file(&path).map_err(|error| {
        ControlError::Internal(format!("failed to delete {}: {error}", path.display()))
    })?;
    Ok(())
}

/// Validate a TOML string using `p2poolv2_config::Config::load` and
/// `validate_stratum_difficulties`.
pub fn validate_toml_with_p2pool_config(toml_content: &str) -> Result<(), ControlError> {
    let mut temp_file = Builder::new()
        .prefix("p2poolv2-dev-ui-validate-")
        .suffix(".toml")
        .tempfile()
        .map_err(|error| {
            ControlError::Internal(format!(
                "failed to create temp file for validation: {error}"
            ))
        })?;

    temp_file
        .write_all(toml_content.as_bytes())
        .map_err(|error| {
            ControlError::Internal(format!("failed to write temp validation file: {error}"))
        })?;
    temp_file.flush().map_err(|error| {
        ControlError::Internal(format!("failed to flush temp validation file: {error}"))
    })?;

    let temp_path = temp_file.path().to_str().ok_or_else(|| {
        ControlError::Internal("temp validation path is not valid UTF-8".to_string())
    })?;

    let loaded = Config::load(temp_path)
        .map_err(|error| ControlError::BadRequest(format!("invalid configuration: {error}")))?;

    loaded
        .validate_stratum_difficulties()
        .map_err(|error| ControlError::BadRequest(format!("invalid configuration: {error}")))?;

    loaded
        .stratum
        .parse()
        .map_err(|error| ControlError::BadRequest(format!("invalid stratum config: {error}")))?;

    Ok(())
}

fn write_toml_file(path: &Path, content: &str) -> Result<(), ControlError> {
    fs::write(path, content).map_err(|error| {
        ControlError::Internal(format!("failed to write {}: {error}", path.display()))
    })
}

fn next_node_id(workspace_dir: &Path, existing: &[NodeConfigSummary]) -> String {
    let used_ids: HashSet<&str> = existing.iter().map(|item| item.id.as_str()).collect();
    let mut index: u32 = 2;
    loop {
        let candidate = format!("node{index}");
        let candidate_path = workspace_dir.join(format!("config-{candidate}.toml"));
        if !used_ids.contains(candidate.as_str()) && !candidate_path.exists() {
            return candidate;
        }
        index += 1;
    }
}

fn next_available_port(base_port: u16, used_ports: &HashSet<u16>) -> u16 {
    let mut port = base_port;
    while used_ports.contains(&port) {
        port = port.saturating_add(1);
    }
    port
}

fn extract_port_from_multiaddr(multiaddr: &str) -> Option<u16> {
    let mut segments = multiaddr.split('/');
    while let Some(segment) = segments.next() {
        if segment == "tcp" {
            return segments.next().and_then(|value| value.parse::<u16>().ok());
        }
    }
    None
}

fn annotate_collisions(summaries: &mut [NodeConfigSummary]) {
    let mut p2p_owners: HashMap<u16, Vec<String>> = HashMap::with_capacity(summaries.len());
    let mut stratum_owners: HashMap<u16, Vec<String>> = HashMap::with_capacity(summaries.len());
    let mut api_owners: HashMap<u16, Vec<String>> = HashMap::with_capacity(summaries.len());
    let mut store_owners: HashMap<String, Vec<String>> = HashMap::with_capacity(summaries.len());

    for summary in summaries.iter() {
        if let Some(port) = summary.p2p_port {
            p2p_owners.entry(port).or_default().push(summary.id.clone());
        }
        stratum_owners
            .entry(summary.stratum_port)
            .or_default()
            .push(summary.id.clone());
        api_owners
            .entry(summary.api_port)
            .or_default()
            .push(summary.id.clone());
        store_owners
            .entry(summary.store_path.clone())
            .or_default()
            .push(summary.id.clone());
    }

    for summary in summaries.iter_mut() {
        if let Some(port) = summary.p2p_port
            && let Some(owners) = p2p_owners.get(&port)
            && owners.len() > 1
        {
            summary.warnings.push(format!(
                "P2P port {port} collides with other nodes: {}",
                owners.join(", ")
            ));
        }
        if let Some(owners) = stratum_owners.get(&summary.stratum_port)
            && owners.len() > 1
        {
            summary.warnings.push(format!(
                "Stratum port {} collides with other nodes: {}",
                summary.stratum_port,
                owners.join(", ")
            ));
        }
        if let Some(owners) = api_owners.get(&summary.api_port)
            && owners.len() > 1
        {
            summary.warnings.push(format!(
                "API port {} collides with other nodes: {}",
                summary.api_port,
                owners.join(", ")
            ));
        }
        if let Some(owners) = store_owners.get(&summary.store_path)
            && owners.len() > 1
        {
            summary.warnings.push(format!(
                "Store path '{}' collides with other nodes: {}",
                summary.store_path,
                owners.join(", ")
            ));
        }
    }
}

fn extract_editable_config(document: &DocumentMut) -> EditableNodeConfig {
    EditableNodeConfig {
        listen_address: get_string(document, "network", "listen_address")
            .unwrap_or_else(|| "/ip4/127.0.0.1/tcp/6884".to_string()),
        dial_peers: get_string_array(document, "network", "dial_peers"),
        store_path: get_string(document, "store", "path")
            .unwrap_or_else(|| "./store.db".to_string()),
        stratum_hostname: get_string(document, "stratum", "hostname")
            .unwrap_or_else(|| "0.0.0.0".to_string()),
        stratum_port: get_u16(document, "stratum", "port").unwrap_or(DEFAULT_STRATUM_PORT),
        start_difficulty: get_u64(document, "stratum", "start_difficulty").unwrap_or(10_000),
        minimum_difficulty: get_u64(document, "stratum", "minimum_difficulty").unwrap_or(100),
        wait_for_chain_sync: get_bool(document, "stratum", "wait_for_chain_sync").unwrap_or(true),
        miner_address: get_string(document, "stratum", "miner_address"),
        bootstrap_address: get_string(document, "stratum", "bootstrap_address").unwrap_or_default(),
        solo_address: get_string(document, "stratum", "solo_address"),
        network: get_string(document, "stratum", "network").unwrap_or_else(|| "signet".to_string()),
        zmqpubhashblock: get_string(document, "stratum", "zmqpubhashblock")
            .unwrap_or_else(|| "tcp://127.0.0.1:28332".to_string()),
        pool_signature: get_string(document, "stratum", "pool_signature"),
        bitcoinrpc_url: get_string(document, "bitcoinrpc", "url")
            .unwrap_or_else(|| "http://127.0.0.1:38332".to_string()),
        bitcoinrpc_username: get_string(document, "bitcoinrpc", "username")
            .unwrap_or_else(|| "p2pool".to_string()),
        bitcoinrpc_password: get_string(document, "bitcoinrpc", "password")
            .unwrap_or_else(|| "p2pool".to_string()),
        api_hostname: get_string(document, "api", "hostname")
            .unwrap_or_else(|| "127.0.0.1".to_string()),
        api_port: get_u16(document, "api", "port").unwrap_or(DEFAULT_API_PORT),
        electrum_enabled: get_bool(document, "electrum", "enabled").unwrap_or(false),
        electrum_hostname: get_string(document, "electrum", "hostname")
            .unwrap_or_else(|| "127.0.0.1".to_string()),
        electrum_port: get_u16(document, "electrum", "port").unwrap_or(DEFAULT_ELECTRUM_PORT),
        log_file: get_string(document, "logging", "file"),
        log_level: get_string(document, "logging", "level").unwrap_or_else(|| "info".to_string()),
        stats_dir: get_string(document, "logging", "stats_dir"),
    }
}

fn apply_editable_config(document: &mut DocumentMut, config: &EditableNodeConfig) {
    set_string(
        document,
        "network",
        "listen_address",
        &config.listen_address,
    );
    set_string_array(document, "network", "dial_peers", &config.dial_peers);

    set_string(document, "store", "path", &config.store_path);

    set_string(document, "stratum", "hostname", &config.stratum_hostname);
    set_i64(document, "stratum", "port", i64::from(config.stratum_port));
    set_i64(
        document,
        "stratum",
        "start_difficulty",
        config.start_difficulty as i64,
    );
    set_i64(
        document,
        "stratum",
        "minimum_difficulty",
        config.minimum_difficulty as i64,
    );
    set_bool(
        document,
        "stratum",
        "wait_for_chain_sync",
        config.wait_for_chain_sync,
    );
    set_optional_string(
        document,
        "stratum",
        "miner_address",
        config.miner_address.as_deref(),
    );
    set_string(
        document,
        "stratum",
        "bootstrap_address",
        &config.bootstrap_address,
    );
    set_optional_string(
        document,
        "stratum",
        "solo_address",
        config.solo_address.as_deref(),
    );
    set_string(document, "stratum", "network", &config.network);
    set_string(
        document,
        "stratum",
        "zmqpubhashblock",
        &config.zmqpubhashblock,
    );
    set_optional_string(
        document,
        "stratum",
        "pool_signature",
        config.pool_signature.as_deref(),
    );

    set_string(document, "bitcoinrpc", "url", &config.bitcoinrpc_url);
    set_string(
        document,
        "bitcoinrpc",
        "username",
        &config.bitcoinrpc_username,
    );
    set_string(
        document,
        "bitcoinrpc",
        "password",
        &config.bitcoinrpc_password,
    );

    set_string(document, "api", "hostname", &config.api_hostname);
    set_i64(document, "api", "port", i64::from(config.api_port));

    if config.electrum_enabled || document.get("electrum").is_some() {
        set_bool(document, "electrum", "enabled", config.electrum_enabled);
        set_string(document, "electrum", "hostname", &config.electrum_hostname);
        set_i64(
            document,
            "electrum",
            "port",
            i64::from(config.electrum_port),
        );
    }

    set_optional_string(document, "logging", "file", config.log_file.as_deref());
    set_string(document, "logging", "level", &config.log_level);
    set_optional_string(
        document,
        "logging",
        "stats_dir",
        config.stats_dir.as_deref(),
    );
}

fn ensure_table<'a>(document: &'a mut DocumentMut, section: &str) -> &'a mut Table {
    if !document.contains_key(section) {
        document[section] = Item::Table(Table::new());
    }
    document[section]
        .as_table_mut()
        .expect("section was initialized as a TOML table")
}

fn set_string(document: &mut DocumentMut, section: &str, key: &str, value: &str) {
    let table = ensure_table(document, section);
    table[key] = toml_edit::value(value);
}

fn set_optional_string(document: &mut DocumentMut, section: &str, key: &str, value: Option<&str>) {
    let table = ensure_table(document, section);
    match value.map(str::trim).filter(|text| !text.is_empty()) {
        Some(text) => {
            table[key] = toml_edit::value(text);
        }
        None => {
            table.remove(key);
        }
    }
}

fn set_i64(document: &mut DocumentMut, section: &str, key: &str, value: i64) {
    let table = ensure_table(document, section);
    table[key] = toml_edit::value(value);
}

fn set_bool(document: &mut DocumentMut, section: &str, key: &str, value: bool) {
    let table = ensure_table(document, section);
    table[key] = toml_edit::value(value);
}

fn set_string_array(document: &mut DocumentMut, section: &str, key: &str, values: &[String]) {
    let table = ensure_table(document, section);
    let cleaned: Vec<&str> = values
        .iter()
        .map(String::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .collect();
    if cleaned.is_empty() {
        table.remove(key);
        return;
    }
    let mut array = Array::new();
    for item in cleaned {
        array.push(item);
    }
    table[key] = Item::Value(TomlValue::Array(array));
}

fn get_string(document: &DocumentMut, section: &str, key: &str) -> Option<String> {
    document
        .get(section)?
        .as_table()?
        .get(key)?
        .as_str()
        .map(ToString::to_string)
}

fn get_u16(document: &DocumentMut, section: &str, key: &str) -> Option<u16> {
    let value = document.get(section)?.as_table()?.get(key)?.as_integer()?;
    u16::try_from(value).ok()
}

fn get_u64(document: &DocumentMut, section: &str, key: &str) -> Option<u64> {
    let value = document.get(section)?.as_table()?.get(key)?.as_integer()?;
    u64::try_from(value).ok()
}

fn get_bool(document: &DocumentMut, section: &str, key: &str) -> Option<bool> {
    document.get(section)?.as_table()?.get(key)?.as_bool()
}

fn get_string_array(document: &DocumentMut, section: &str, key: &str) -> Vec<String> {
    let Some(array) = document
        .get(section)
        .and_then(Item::as_table)
        .and_then(|table| table.get(key))
        .and_then(Item::as_array)
    else {
        return Vec::new();
    };
    let mut results = Vec::with_capacity(array.len());
    for item in array.iter() {
        if let Some(text) = item.as_str() {
            results.push(text.to_string());
        }
    }
    results
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn sample_config_toml() -> &'static str {
        r#"
# Top comment preserved
[network]
listen_address = "/ip4/127.0.0.1/tcp/6884"
max_pending_incoming = 10
max_pending_outgoing = 10
max_established_incoming = 50
max_established_outgoing = 50
max_established_per_peer = 2
max_workbase_per_second = 10
max_userworkbase_per_second = 10
max_miningshare_per_second = 100
max_inventory_per_second = 100
max_transaction_per_second = 100
max_requests_per_second = 100
dial_timeout_secs = 10

[store]
path = "./store.db"
pplns_ttl_days = 7

[stratum]
hostname = "0.0.0.0"
port = 3333
start_difficulty = 10000
minimum_difficulty = 100
solo_address = "tb1qyazxde6558qj6z3d9np5e6msmrspwpf6k0qggk"
bootstrap_address = "tb1qyazxde6558qj6z3d9np5e6msmrspwpf6k0qggk"
zmqpubhashblock = "tcp://127.0.0.1:28332"
network = "signet"
version_mask = "1fffe000"
pool_signature = "P2Poolv2"

[bitcoinrpc]
url = "http://127.0.0.1:38332"
username = "p2pool"
password = "p2pool"

[logging]
file = "./logs/p2pool.log"
console = true
level = "info"
stats_dir = "./logs/stats"

[api]
hostname = "127.0.0.1"
port = 46884
"#
    }

    #[test]
    fn discovery_skips_sample_configs() {
        let temp_dir = TempDir::new().unwrap();
        fs::write(
            temp_dir.path().join("config.sample.toml"),
            sample_config_toml(),
        )
        .unwrap();
        fs::write(
            temp_dir.path().join("config-docker.sample.toml"),
            sample_config_toml(),
        )
        .unwrap();
        fs::write(
            temp_dir.path().join("config-dev.toml"),
            sample_config_toml(),
        )
        .unwrap();

        let summaries = discover_node_configs(temp_dir.path()).unwrap();
        assert_eq!(summaries.len(), 1);
        assert_eq!(summaries[0].id, "dev");
        assert!(summaries[0].is_primary);
    }

    #[test]
    fn create_node_assigns_non_colliding_ports_and_dial_peers() {
        let temp_dir = TempDir::new().unwrap();
        fs::write(
            temp_dir.path().join("config-dev.toml"),
            sample_config_toml(),
        )
        .unwrap();

        let created = create_node_config(temp_dir.path(), CreateNodeRequest::default()).unwrap();
        assert_eq!(created.summary.id, "node2");
        assert_eq!(created.summary.p2p_port, Some(6885));
        assert_eq!(created.summary.stratum_port, 3334);
        assert_eq!(created.summary.api_port, 46885);
        assert_eq!(created.summary.store_path, "./store-node2.db");
        assert_eq!(
            created.summary.dial_peers,
            vec!["/ip4/127.0.0.1/tcp/6884".to_string()]
        );
        assert!(created.summary.warnings.is_empty());
    }

    #[test]
    fn structured_update_preserves_comments() {
        let temp_dir = TempDir::new().unwrap();
        fs::write(
            temp_dir.path().join("config-dev.toml"),
            sample_config_toml(),
        )
        .unwrap();

        let mut detail = read_node_config(temp_dir.path(), "dev").unwrap();
        detail.editable.start_difficulty = 1;
        detail.editable.minimum_difficulty = 1;

        let updated = update_node_config(
            temp_dir.path(),
            "dev",
            UpdateNodeConfigRequest::Structured {
                config: Box::new(detail.editable),
            },
        )
        .unwrap();
        assert!(updated.raw_toml.contains("# Top comment preserved"));
        assert_eq!(updated.summary.start_difficulty, 1);
        assert_eq!(updated.summary.minimum_difficulty, 1);
    }

    #[test]
    fn rejects_invalid_difficulty_config() {
        let temp_dir = TempDir::new().unwrap();
        fs::write(
            temp_dir.path().join("config-dev.toml"),
            sample_config_toml(),
        )
        .unwrap();

        let mut detail = read_node_config(temp_dir.path(), "dev").unwrap();
        detail.editable.start_difficulty = 10;
        detail.editable.minimum_difficulty = 100;

        let result = update_node_config(
            temp_dir.path(),
            "dev",
            UpdateNodeConfigRequest::Structured {
                config: Box::new(detail.editable),
            },
        );
        assert!(result.is_err());
    }

    #[test]
    fn rejects_path_traversal_node_id() {
        assert!(validate_node_id("../etc/passwd").is_err());
    }
}
