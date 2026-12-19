export interface NodeRuntimeStatus {
  running: boolean;
  pid: number | null;
  uptime_secs: number | null;
  last_exit_code: number | null;
}

export interface NodeConfigSummary {
  id: string;
  filename: string;
  path: string;
  is_primary: boolean;
  listen_address: string;
  p2p_port: number | null;
  dial_peers: string[];
  store_path: string;
  stratum_port: number;
  start_difficulty: number;
  minimum_difficulty: number;
  wait_for_chain_sync: boolean;
  miner_address: string | null;
  network: string;
  bitcoinrpc_url: string;
  api_hostname: string;
  api_port: number;
  electrum_enabled: boolean;
  electrum_port: number;
  log_file: string | null;
  stats_dir: string | null;
  warnings: string[];
}

export interface NodeListEntry extends NodeConfigSummary {
  status: NodeRuntimeStatus;
  dashboard_url: string;
}

export interface EditableNodeConfig {
  listen_address: string;
  dial_peers: string[];
  store_path: string;
  stratum_hostname: string;
  stratum_port: number;
  start_difficulty: number;
  minimum_difficulty: number;
  wait_for_chain_sync: boolean;
  miner_address: string | null;
  bootstrap_address: string;
  solo_address: string | null;
  network: string;
  zmqpubhashblock: string;
  pool_signature: string | null;
  bitcoinrpc_url: string;
  bitcoinrpc_username: string;
  bitcoinrpc_password: string;
  api_hostname: string;
  api_port: number;
  electrum_enabled: boolean;
  electrum_hostname: string;
  electrum_port: number;
  log_file: string | null;
  log_level: string;
  stats_dir: string | null;
}

export interface NodeConfigDetail {
  summary: NodeConfigSummary;
  editable: EditableNodeConfig;
  raw_toml: string;
}

export interface ChainInfo {
  chain_tip_blockhash?: string;
  chain_tip_height?: number;
  genesis_blockhash?: string;
  top_candidate_blockhash?: string | null;
  top_candidate_height?: number | null;
  total_work?: string;
}

export interface PeerEntry {
  peer_id: string;
  address: string;
  ip: string;
  direction: string;
  connected_secs: number;
}

export interface NodeTelemetry {
  id: string;
  filename: string;
  api_url: string;
  dashboard_url: string;
  listen_address: string;
  stratum_port: number;
  network: string;
  process_status: NodeRuntimeStatus;
  reachable: boolean;
  chain_info: ChainInfo | null;
  peers: PeerEntry[] | null;
  recent_shares: unknown[] | null;
  found_blocks: unknown[] | null;
}

export interface ClusterOverview {
  nodes: NodeTelemetry[];
}

export interface BitcoindStatus {
  container_running: boolean;
  rpc_reachable: boolean;
  chain: string | null;
  blocks: number | null;
  headers: number | null;
  initial_block_download: boolean | null;
  version: number | null;
  rpc_url: string;
}

export interface MineBlockResult {
  stdout: string;
  status: BitcoindStatus;
}

export interface MinerStatus {
  container_running: boolean;
  pool_url: string;
  pool_user: string;
  threads: number;
  duty: number;
}

export interface DerivedShareAddress {
  bitcoin_address: string;
  witness_program: string;
  share_address: string;
  network: string;
}

export interface LogLine {
  timestamp_ms: number;
  stream: string;
  line: string;
}

export interface SimNodeStatus {
  index: number;
  api_url: string;
  dashboard_url: string;
  reachable: boolean;
  tip_height: number | null;
  peer_count: number;
  found_blocks: number;
}

export interface SimStatus {
  binary_built: boolean;
  regtest_container_running: boolean;
  regtest_rpc_reachable: boolean;
  regtest_blocks: number | null;
  swarm_running: boolean;
  nodes: SimNodeStatus[];
}

export interface StartSwarmRequest {
  node_count: number;
  ideal_block_time: number;
  shares_per_block: number;
  latency_ms: number;
  dial_fanout: number;
}

async function requestJson<T>(url: string, init?: RequestInit): Promise<T> {
  const response = await fetch(url, {
    ...init,
    headers: {
      "Content-Type": "application/json",
      ...(init?.headers ?? {}),
    },
  });
  const text = await response.text();
  const payload = text ? JSON.parse(text) : {};
  if (!response.ok) {
    const message =
      typeof payload?.error === "string"
        ? payload.error
        : `Request failed with status ${response.status}`;
    throw new Error(message);
  }
  return payload as T;
}

export const api = {
  listNodes: () => requestJson<{ nodes: NodeListEntry[] }>("/api/nodes"),
  getNodeConfig: (id: string) =>
    requestJson<NodeConfigDetail>(`/api/nodes/${encodeURIComponent(id)}/config`),
  saveStructuredConfig: (id: string, config: EditableNodeConfig) =>
    requestJson<NodeConfigDetail>(`/api/nodes/${encodeURIComponent(id)}/config`, {
      method: "PUT",
      body: JSON.stringify({ mode: "structured", config }),
    }),
  saveRawConfig: (id: string, rawToml: string) =>
    requestJson<NodeConfigDetail>(`/api/nodes/${encodeURIComponent(id)}/config`, {
      method: "PUT",
      body: JSON.stringify({ mode: "raw", raw_toml: rawToml }),
    }),
  createNode: (payload: { id?: string; clone_from?: string }) =>
    requestJson<NodeConfigDetail>("/api/nodes", {
      method: "POST",
      body: JSON.stringify(payload),
    }),
  deleteNode: (id: string) =>
    requestJson<{ message: string }>(`/api/nodes/${encodeURIComponent(id)}`, {
      method: "DELETE",
    }),
  startNode: (id: string) =>
    requestJson<NodeRuntimeStatus>(`/api/nodes/${encodeURIComponent(id)}/start`, {
      method: "POST",
    }),
  stopNode: (id: string) =>
    requestJson<NodeRuntimeStatus>(`/api/nodes/${encodeURIComponent(id)}/stop`, {
      method: "POST",
    }),
  restartNode: (id: string) =>
    requestJson<NodeRuntimeStatus>(`/api/nodes/${encodeURIComponent(id)}/restart`, {
      method: "POST",
    }),
  clusterOverview: () => requestJson<ClusterOverview>("/api/cluster/overview"),
  bitcoindStatus: () => requestJson<BitcoindStatus>("/api/bitcoind/status"),
  startBitcoind: () =>
    requestJson<{ message: string }>("/api/bitcoind/start", { method: "POST" }),
  stopBitcoind: () =>
    requestJson<{ message: string }>("/api/bitcoind/stop", { method: "POST" }),
  mineBitcoindBlock: (rewardAddress?: string) =>
    requestJson<MineBlockResult>("/api/bitcoind/mine-block", {
      method: "POST",
      body: JSON.stringify({ reward_address: rewardAddress || null }),
    }),
  minerStatus: () => requestJson<MinerStatus>("/api/miner/status"),
  saveMinerConfig: (config: {
    pool_url: string;
    pool_user: string;
    threads: number;
    duty: number;
  }) =>
    requestJson<MinerStatus>("/api/miner/config", {
      method: "PUT",
      body: JSON.stringify(config),
    }),
  startMiner: () =>
    requestJson<{ message: string }>("/api/miner/start", { method: "POST" }),
  stopMiner: () =>
    requestJson<{ message: string }>("/api/miner/stop", { method: "POST" }),
  encodeAddress: (witnessProgram: string, network: string) =>
    requestJson<{ share_address: string; network: string }>("/api/address/encode", {
      method: "POST",
      body: JSON.stringify({ witness_program: witnessProgram, network }),
    }),
  deriveAddress: (network: string, label?: string) =>
    requestJson<DerivedShareAddress>("/api/address/derive", {
      method: "POST",
      body: JSON.stringify({ network, label: label || null }),
    }),
  simStatus: () => requestJson<SimStatus>("/api/sim/status"),
  startSimRegtest: () =>
    requestJson<{ message: string }>("/api/sim/regtest/start", {
      method: "POST",
    }),
  stopSimRegtest: () =>
    requestJson<{ message: string }>("/api/sim/regtest/stop", {
      method: "POST",
    }),
  startSimSwarm: (request: StartSwarmRequest) =>
    requestJson<{ message: string }>("/api/sim/swarm/start", {
      method: "POST",
      body: JSON.stringify(request),
    }),
  stopSimSwarm: () =>
    requestJson<{ message: string }>("/api/sim/swarm/stop", {
      method: "POST",
    }),
  simMetrics: () => requestJson<{ message: string }>("/api/sim/metrics"),
};

export function websocketUrl(path: string): string {
  const protocol = window.location.protocol === "https:" ? "wss:" : "ws:";
  return `${protocol}//${window.location.host}${path}`;
}
