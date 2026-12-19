# P2Poolv2 Dev UI (`p2poolv2_dev_ui`)

A local web-based developer UI (Rust/Axum backend + React/TypeScript/Tailwind SPA) for configuring, running, and inspecting a multi-node P2Poolv2 development environment from one localhost UI.

## What it does

- **Cluster Overview**: Live status of Bitcoin Core (chain, height, IBD), `mujina_minerd`, and all managed P2Poolv2 nodes (start/stop/restart, tip height, peer count, links to each node's built-in dashboard).
- **Nodes & Configs**: Auto-discovers `config.toml` and `config-*.toml` in the workspace root (skipping `*.sample.toml`), edits configs via a Structured Form or Raw TOML editor with comment preservation (`toml_edit`) and live validation against `p2poolv2_config`, detects port/store collisions, clones new `config-node<N>.toml` nodes with automatic non-colliding ports/paths/peer wiring, and streams live stdout/stderr logs over WebSocket.
- **Bitcoin Core (Docker)**: Start/stop `bitcoind`, inspect height and `initialblockdownload` status, mine a fresh signet block (`--set-block-time`) to clear IBD, and stream container logs.
- **CPU Miner (`mujina_minerd`)**: Configure `MUJINA_POOL_URL`, `MUJINA_POOL_USER`, thread count, and duty cycle in `docker/.env`, start/stop the container, and stream live miner logs.
- **No-PoW Simulator (`p2poolv2_sim`)**: Launch an isolated regtest `bitcoind` (RPC `:19443`, ZMQ `:28333` — no conflict with signet), start/stop a multi-node `p2poolv2_sim` swarm with configurable node count, share interval, shares-per-block, latency, and dial fanout, view live node tips/peers/found blocks, and run `metrics.sh`.
- **Share-Chain Address Helper**: Derive a share-chain address (`p2pool1...` / `sp2pool1...` / `tp2pool1...` / `rp2pool1...`) from the Docker `bitcoind` wallet's public `witness_program` via `p2poolv2_wallet::Address::from_output_key` and apply it directly to any node config, or encode an external 64-char hex Taproot `witness_program`.

## Security

- Binds strictly to `127.0.0.1` (default port `47884`).
- Never generates or handles private keys (uses public Taproot output keys only, matching `p2poolv2_cli address`).
- Validates node IDs against path traversal and validates every TOML write through `p2poolv2_config::Config::load` before saving.

## Prerequisites

- Rust toolchain per [rust-toolchain.toml](../rust-toolchain.toml)
- Node.js 20+ and npm (for building the frontend UI)
- Docker (for `bitcoind`, `mujina_minerd`, and the simulator's regtest `bitcoind`)

## Quick Start

From the repository root:

```sh
# 1. Build the p2poolv2 node binary (used when starting nodes from the UI)
just build

# 2. Install and build the Dev UI frontend
npm --prefix p2poolv2_dev_ui/ui install
just dev-ui-build

# 3. Start the Dev UI
just dev-ui
```

Open **`http://127.0.0.1:47884`** in your browser.

To also use the **No-PoW Simulator** tab, build the sim binary once:

```sh
cargo build --release -p p2poolv2_sim --features sim
```

## CLI Options

```sh
cargo run -p p2poolv2_dev_ui -- --help
```

- `--port <PORT>` (default `47884`, always bound to `127.0.0.1`)
- `--workspace-dir <PATH>` (default `.`)
- `--ui-dir <PATH>` (default `p2poolv2_dev_ui/ui/dist`)
- `--p2pool-bin <PATH>` (auto-detects `target/release/p2poolv2`, then `target/debug/p2poolv2`)

## Development

For frontend hot reload while working on the UI, run the backend in one terminal and Vite in another (Vite proxies `/api` and `/ws` to `127.0.0.1:47884`):

```sh
# Terminal 1
just dev-ui

# Terminal 2
npm --prefix p2poolv2_dev_ui/ui run dev
```

Run backend tests, clippy, and formatting checks:

```sh
cargo nextest run -p p2poolv2_dev_ui
cargo clippy -p p2poolv2_dev_ui --all-targets --all-features -- -D warnings
cargo fmt --all -- --check
```
