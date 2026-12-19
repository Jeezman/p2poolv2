// SPDX-FileCopyrightText: 2026 P2Poolv2 Developers (see AUTHORS)
//
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Share chain address encoding and derivation helper.
//!
//! Encodes a 32-byte taproot output key (`witness_program`) into a P2Poolv2
//! share chain address (`p2pool1...`, `sp2pool1...`, `tp2pool1...`,
//! `rp2pool1...`). Never generates or handles private keys.

use crate::error::ControlError;
use bitcoin::Network;
use bitcoin::hex::FromHex;
use bitcoin::secp256k1::XOnlyPublicKey;
use p2poolv2_config::Chain;
use p2poolv2_wallet::{Address, expected_hrp};
use serde::Serialize;
use std::path::Path;
use tokio::process::Command;

/// Expected byte length of a taproot witness v1 output key.
const OUTPUT_KEY_LENGTH: usize = 32;

/// Result of deriving a share chain address from the bitcoind wallet.
#[derive(Debug, Clone, Serialize)]
pub struct DerivedShareAddress {
    /// Taproot bitcoin address returned by bitcoind (`tb1p...` etc.).
    pub bitcoin_address: String,
    /// 64-char hex taproot output key (`witness_program`).
    pub witness_program: String,
    /// Encoded P2Poolv2 share chain address (`sp2pool1...` etc.).
    pub share_address: String,
    /// Network name used for encoding.
    pub network: String,
}

/// Parse a share chain network name (`main`, `testnet4`, `testnet5`, `signet`,
/// `regtest`) into its corresponding Bitcoin network.
pub fn parse_network_name(network_name: &str) -> Result<Network, ControlError> {
    let chain = network_name.parse::<Chain>().map_err(|_| {
        ControlError::BadRequest(format!(
            "unknown network '{network_name}', expected main, testnet4, testnet5, signet or regtest"
        ))
    })?;
    let network = chain.bitcoin_network();
    expected_hrp(network).map_err(|_| {
        ControlError::BadRequest(format!(
            "network '{network_name}' does not have a share chain address prefix"
        ))
    })?;
    Ok(network)
}

/// Encode a 64-char hex taproot `witness_program` into a share chain address.
pub fn encode_witness_program(
    witness_program_hex: &str,
    network_name: &str,
) -> Result<String, ControlError> {
    let network = parse_network_name(network_name)?;
    let trimmed = witness_program_hex.trim();
    if trimmed.is_empty() {
        return Err(ControlError::BadRequest(
            "witness_program must not be empty".to_string(),
        ));
    }
    let output_key_bytes = Vec::from_hex(trimmed).map_err(|error| {
        ControlError::BadRequest(format!("witness_program is not valid hex: {error}"))
    })?;
    if output_key_bytes.len() != OUTPUT_KEY_LENGTH {
        return Err(ControlError::BadRequest(format!(
            "witness_program is {} bytes, expected {OUTPUT_KEY_LENGTH} for a taproot output key",
            output_key_bytes.len()
        )));
    }
    let output_key = XOnlyPublicKey::from_slice(&output_key_bytes).map_err(|error| {
        ControlError::BadRequest(format!(
            "witness_program is not a valid taproot output key: {error}"
        ))
    })?;
    let address = Address::from_output_key(output_key, network).map_err(|error| {
        ControlError::BadRequest(format!("failed to encode share chain address: {error}"))
    })?;
    Ok(address.to_string())
}

/// Ask the Docker `bitcoind` container's `miner` wallet for a new `bech32m`
/// taproot address and encode its public `witness_program` as a share chain
/// address.
pub async fn derive_from_docker_bitcoind(
    workspace_dir: &Path,
    network_name: &str,
    label: &str,
) -> Result<DerivedShareAddress, ControlError> {
    let _network = parse_network_name(network_name)?;
    let safe_label = sanitize_wallet_label(label)?;
    let compose_file = workspace_dir.join("docker").join("docker-compose.yml");

    ensure_miner_wallet_loaded(&compose_file).await?;

    let address_output = Command::new("docker")
        .arg("compose")
        .arg("-f")
        .arg(&compose_file)
        .arg("exec")
        .arg("-T")
        .arg("bitcoind")
        .arg("bcli")
        .arg("-rpcwallet=miner")
        .arg("getnewaddress")
        .arg(&safe_label)
        .arg("bech32m")
        .output()
        .await
        .map_err(|error| ControlError::Internal(format!("failed to invoke docker: {error}")))?;

    if !address_output.status.success() {
        let stderr = String::from_utf8_lossy(&address_output.stderr);
        return Err(ControlError::Internal(format!(
            "bitcoind getnewaddress failed: {}",
            stderr.trim()
        )));
    }

    let bitcoin_address = String::from_utf8_lossy(&address_output.stdout)
        .trim()
        .to_string();

    let info_output = Command::new("docker")
        .arg("compose")
        .arg("-f")
        .arg(&compose_file)
        .arg("exec")
        .arg("-T")
        .arg("bitcoind")
        .arg("bcli")
        .arg("-rpcwallet=miner")
        .arg("getaddressinfo")
        .arg(&bitcoin_address)
        .output()
        .await
        .map_err(|error| ControlError::Internal(format!("failed to invoke docker: {error}")))?;

    if !info_output.status.success() {
        let stderr = String::from_utf8_lossy(&info_output.stderr);
        return Err(ControlError::Internal(format!(
            "bitcoind getaddressinfo failed: {}",
            stderr.trim()
        )));
    }

    let info_json: serde_json::Value =
        serde_json::from_slice(&info_output.stdout).map_err(|error| {
            ControlError::Internal(format!("failed to parse getaddressinfo JSON: {error}"))
        })?;

    let witness_program = info_json
        .get("witness_program")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| {
            ControlError::Internal("getaddressinfo did not return witness_program".to_string())
        })?
        .to_string();

    let share_address = encode_witness_program(&witness_program, network_name)?;

    Ok(DerivedShareAddress {
        bitcoin_address,
        witness_program,
        share_address,
        network: network_name.to_string(),
    })
}

/// Ensure the `miner` wallet is loaded (or created) inside the Docker
/// `bitcoind` container.
pub async fn ensure_miner_wallet_loaded(compose_file: &Path) -> Result<(), ControlError> {
    let load_output = Command::new("docker")
        .arg("compose")
        .arg("-f")
        .arg(compose_file)
        .arg("exec")
        .arg("-T")
        .arg("bitcoind")
        .arg("bcli")
        .arg("loadwallet")
        .arg("miner")
        .output()
        .await
        .map_err(|error| ControlError::Internal(format!("failed to invoke docker: {error}")))?;

    if load_output.status.success() {
        return Ok(());
    }

    let load_stderr = String::from_utf8_lossy(&load_output.stderr);
    if load_stderr.contains("is already loaded") {
        return Ok(());
    }

    let create_output = Command::new("docker")
        .arg("compose")
        .arg("-f")
        .arg(compose_file)
        .arg("exec")
        .arg("-T")
        .arg("bitcoind")
        .arg("bcli")
        .arg("createwallet")
        .arg("miner")
        .output()
        .await
        .map_err(|error| ControlError::Internal(format!("failed to invoke docker: {error}")))?;

    if create_output.status.success() {
        return Ok(());
    }

    let create_stderr = String::from_utf8_lossy(&create_output.stderr);
    if create_stderr.contains("already exists") {
        return Ok(());
    }

    Err(ControlError::Internal(format!(
        "failed to load or create bitcoind miner wallet: {}",
        create_stderr.trim()
    )))
}

/// Validate a single-token wallet label (avoiding whitespace because `bcli`
/// expands `$@` unquoted).
fn sanitize_wallet_label(label: &str) -> Result<String, ControlError> {
    let trimmed = label.trim();
    if trimmed.is_empty() {
        return Ok("p2pool".to_string());
    }
    let valid = trimmed
        .chars()
        .all(|character| character.is_ascii_alphanumeric() || character == '-' || character == '_');
    if !valid {
        return Err(ControlError::BadRequest(
            "wallet label must contain only ASCII letters, digits, '-' or '_'".to_string(),
        ));
    }
    Ok(trimmed.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORKED_OUTPUT_KEY: &str =
        "a3ea4c1c5f042ae7fbd086bc7f30e2a08c8b6753c4631db7d4b1fcb3ab941900";

    #[test]
    fn encodes_signet_witness_program() {
        let encoded = encode_witness_program(WORKED_OUTPUT_KEY, "signet").unwrap();
        assert!(encoded.starts_with("sp2pool1p"));
    }

    #[test]
    fn encodes_mainnet_witness_program() {
        let encoded = encode_witness_program(WORKED_OUTPUT_KEY, "main").unwrap();
        assert!(encoded.starts_with("p2pool1p"));
    }

    #[test]
    fn rejects_twenty_byte_witness_program() {
        let twenty_byte_hex = "a04ba5edf84206768d4291e2a80eca16f99bcf40";
        let result = encode_witness_program(twenty_byte_hex, "signet");
        assert!(result.is_err());
    }

    #[test]
    fn rejects_unknown_network() {
        let result = encode_witness_program(WORKED_OUTPUT_KEY, "dogecoin");
        assert!(result.is_err());
    }

    #[test]
    fn sanitize_wallet_label_defaults_when_empty() {
        assert_eq!(sanitize_wallet_label("   ").unwrap(), "p2pool");
    }

    #[test]
    fn sanitize_wallet_label_rejects_spaces() {
        assert!(sanitize_wallet_label("my label").is_err());
    }
}
