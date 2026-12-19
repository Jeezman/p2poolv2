import { useCallback, useEffect, useState } from "react";
import {
  AlertTriangle,
  BarChart3,
  ExternalLink,
  Play,
  RefreshCw,
  Square,
  Wifi,
} from "lucide-react";
import { api, SimStatus } from "../api/client";

export function SimulatorPage() {
  const [status, setStatus] = useState<SimStatus | null>(null);
  const [nodeCount, setNodeCount] = useState(5);
  const [idealBlockTime, setIdealBlockTime] = useState(1);
  const [sharesPerBlock, setSharesPerBlock] = useState(20);
  const [latencyMs, setLatencyMs] = useState(50);
  const [dialFanout, setDialFanout] = useState(3);
  const [busyAction, setBusyAction] = useState<string | null>(null);
  const busy = busyAction !== null;
  const [refreshing, setRefreshing] = useState(false);
  const [lastUpdated, setLastUpdated] = useState<Date | null>(null);
  const [metricsText, setMetricsText] = useState<string | null>(null);
  const [feedback, setFeedback] = useState<{
    kind: "success" | "error";
    text: string;
  } | null>(null);

  const refresh = useCallback(async (manual = false) => {
    if (manual) {
      setRefreshing(true);
    }
    const startedAt = Date.now();
    try {
      const next = await api.simStatus();
      setStatus(next);
      setLastUpdated(new Date());
    } catch (err) {
      setFeedback({
        kind: "error",
        text: err instanceof Error ? err.message : "Failed to fetch sim status",
      });
    } finally {
      if (manual) {
        const elapsed = Date.now() - startedAt;
        if (elapsed < 350) {
          await new Promise((resolve) =>
            window.setTimeout(resolve, 350 - elapsed),
          );
        }
        setRefreshing(false);
      }
    }
  }, []);

  useEffect(() => {
    void refresh();
    const timer = window.setInterval(() => {
      void refresh();
    }, 3000);
    return () => window.clearInterval(timer);
  }, [refresh]);

  async function runAction(label: string, action: () => Promise<string>) {
    setBusyAction(label);
    setFeedback(null);
    try {
      const output = await action();
      setFeedback({ kind: "success", text: output || "Done." });
      await refresh();
    } catch (err) {
      setFeedback({
        kind: "error",
        text: err instanceof Error ? err.message : "Simulator action failed",
      });
    } finally {
      setBusyAction(null);
    }
  }

  async function handleFetchMetrics() {
    setBusyAction("metrics");
    setFeedback(null);
    try {
      const res = await api.simMetrics();
      setMetricsText(res.message);
    } catch (err) {
      setFeedback({
        kind: "error",
        text: err instanceof Error ? err.message : "Failed to collect metrics",
      });
    } finally {
      setBusyAction(null);
    }
  }

  return (
    <div className="space-y-6">
      <div className="flex items-center justify-between">
        <div>
          <h2 className="text-xl font-semibold text-zinc-100">
            No-PoW Simulator (<code className="text-amber-300">p2poolv2_sim</code>)
          </h2>
          <p className="text-sm text-zinc-400">
            Emit share-chain blocks every second on your laptop with real P2P
            gossip, uncles, PPLNS payouts, and an isolated regtest{" "}
            <code className="text-zinc-300">bitcoind</code> (RPC :19443, ZMQ
            :28333).
          </p>
        </div>
        <div className="flex items-center gap-3">
          {lastUpdated && (
            <span className="text-xs text-zinc-500">
              Updated {lastUpdated.toLocaleTimeString()}
            </span>
          )}
          <button
            type="button"
            disabled={refreshing}
            onClick={() => void refresh(true)}
            className="inline-flex cursor-pointer items-center gap-2 rounded-lg border border-zinc-700 bg-zinc-900 px-3 py-2 text-xs font-medium text-zinc-200 transition hover:bg-zinc-800 active:scale-[0.97] disabled:opacity-60"
          >
            <RefreshCw
              className={`h-3.5 w-3.5 ${refreshing ? "animate-spin text-amber-400" : ""}`}
            />
            {refreshing ? "Refreshing..." : "Refresh"}
          </button>
        </div>
      </div>

      {status && !status.binary_built && (
        <div className="rounded-xl border border-amber-500/35 bg-amber-500/10 p-4 text-xs text-amber-200 space-y-1.5">
          <div className="flex items-center gap-2 font-semibold">
            <AlertTriangle className="h-4 w-4 shrink-0" />
            <span>
              <code>target/release/p2poolv2_sim</code> is not built yet
            </span>
          </div>
          <p className="text-amber-200/80">
            Build it once from the repo root, then click Refresh:
          </p>
          <code className="block rounded bg-zinc-950/80 px-3 py-2 text-amber-300">
            cargo build --release -p p2poolv2_sim --features sim
          </code>
        </div>
      )}

      {feedback && (
        <div
          className={`rounded-lg border px-4 py-3 text-xs font-mono whitespace-pre-wrap ${
            feedback.kind === "success"
              ? "border-emerald-500/30 bg-emerald-500/10 text-emerald-200"
              : "border-red-500/30 bg-red-500/10 text-red-200"
          }`}
        >
          {feedback.text}
        </div>
      )}

      <div className="grid grid-cols-1 gap-6 lg:grid-cols-2">
        <div className="rounded-xl border border-zinc-800 bg-zinc-900/40 p-5 space-y-4">
          <div className="flex items-center justify-between">
            <div>
              <h3 className="text-sm font-semibold text-zinc-100">
                1. Isolated Regtest Bitcoin Core
              </h3>
              <p className="text-xs text-zinc-400">
                Runs alongside signet without port conflicts.
              </p>
            </div>
            <span
              className={`rounded-full px-2.5 py-0.5 text-[11px] font-medium ${
                status?.regtest_rpc_reachable
                  ? "bg-emerald-500/15 text-emerald-300 border border-emerald-500/25"
                  : "bg-zinc-800 text-zinc-400 border border-zinc-700"
              }`}
            >
              {status?.regtest_rpc_reachable
                ? `Height ${status.regtest_blocks ?? 0}`
                : status?.regtest_container_running
                  ? "Starting"
                  : "Stopped"}
            </span>
          </div>

          <div className="flex flex-wrap gap-2">
            <button
              type="button"
              disabled={busy || Boolean(status?.regtest_rpc_reachable)}
              onClick={() =>
                void runAction("regtest-start", async () =>
                  (await api.startSimRegtest()).message,
                )
              }
              className="inline-flex items-center gap-1.5 rounded-lg bg-emerald-600 px-3.5 py-2 text-xs font-medium text-white hover:bg-emerald-500 disabled:opacity-50"
            >
              <Play className="h-3.5 w-3.5" />
              {busyAction === "regtest-start"
                ? "Starting Regtest..."
                : "Start & Prime Regtest (101 blocks)"}
            </button>
            <button
              type="button"
              disabled={busy || !status?.regtest_container_running}
              onClick={() =>
                void runAction("regtest-stop", async () =>
                  (await api.stopSimRegtest()).message,
                )
              }
              className="inline-flex items-center gap-1.5 rounded-lg bg-red-600/80 px-3.5 py-2 text-xs font-medium text-white hover:bg-red-500 disabled:opacity-50"
            >
              <Square className="h-3.5 w-3.5" />
              {busyAction === "regtest-stop" ? "Stopping..." : "Stop Regtest"}
            </button>
          </div>
        </div>

        <div className="rounded-xl border border-zinc-800 bg-zinc-900/40 p-5 space-y-4">
          <div className="flex items-center justify-between">
            <div>
              <h3 className="text-sm font-semibold text-zinc-100">
                2. Sim Swarm Controls
              </h3>
              <p className="text-xs text-zinc-400">
                Launches N no-PoW nodes via <code>run-swarm.sh</code>.
              </p>
            </div>
            <span
              className={`rounded-full px-2.5 py-0.5 text-[11px] font-medium ${
                status?.swarm_running
                  ? "bg-emerald-500/15 text-emerald-300 border border-emerald-500/25"
                  : "bg-zinc-800 text-zinc-400 border border-zinc-700"
              }`}
            >
              {status?.swarm_running
                ? `${status.nodes.filter((node) => node.reachable).length} Running`
                : "Stopped"}
            </span>
          </div>

          <div className="grid grid-cols-2 gap-3 sm:grid-cols-3">
            <SimNumberInput
              label="Nodes (1-20)"
              value={nodeCount}
              onChange={setNodeCount}
            />
            <SimNumberInput
              label="Share Sec (1-60)"
              value={idealBlockTime}
              onChange={setIdealBlockTime}
            />
            <SimNumberInput
              label="Shares / Block"
              value={sharesPerBlock}
              onChange={setSharesPerBlock}
            />
            <SimNumberInput
              label="Latency (ms)"
              value={latencyMs}
              onChange={setLatencyMs}
            />
            <SimNumberInput
              label="Dial Fanout"
              value={dialFanout}
              onChange={setDialFanout}
            />
          </div>

          <div className="flex flex-wrap gap-2">
            <button
              type="button"
              disabled={
                busy ||
                !status?.binary_built ||
                !status?.regtest_rpc_reachable ||
                status?.swarm_running
              }
              onClick={() =>
                void runAction(
                  "swarm-start",
                  async () =>
                    (
                      await api.startSimSwarm({
                        node_count: nodeCount,
                        ideal_block_time: idealBlockTime,
                        shares_per_block: sharesPerBlock,
                        latency_ms: latencyMs,
                        dial_fanout: dialFanout,
                      })
                    ).message,
                )
              }
              className="inline-flex items-center gap-1.5 rounded-lg bg-amber-500 px-3.5 py-2 text-xs font-semibold text-zinc-950 hover:bg-amber-400 disabled:opacity-50"
            >
              <Play className="h-3.5 w-3.5" />
              {busyAction === "swarm-start"
                ? "Starting Swarm..."
                : "Start Sim Swarm"}
            </button>
            <button
              type="button"
              disabled={
                busy ||
                (!status?.swarm_running && (status?.nodes.length ?? 0) === 0)
              }
              onClick={() =>
                void runAction("swarm-stop", async () =>
                  (await api.stopSimSwarm()).message,
                )
              }
              className="inline-flex items-center gap-1.5 rounded-lg bg-red-600/80 px-3.5 py-2 text-xs font-medium text-white hover:bg-red-500 disabled:opacity-50"
            >
              <Square className="h-3.5 w-3.5" />
              {busyAction === "swarm-stop" ? "Stopping..." : "Stop Swarm"}
            </button>
            <button
              type="button"
              disabled={busy || !status?.swarm_running}
              onClick={() => void handleFetchMetrics()}
              className="inline-flex items-center gap-1.5 rounded-lg border border-zinc-700 bg-zinc-800 px-3.5 py-2 text-xs font-medium text-zinc-200 hover:bg-zinc-700 disabled:opacity-50"
            >
              <BarChart3 className="h-3.5 w-3.5" />
              {busyAction === "metrics" ? "Running..." : "Run metrics.sh"}
            </button>
          </div>
        </div>
      </div>

      {status && status.nodes.length > 0 && (
        <div className="rounded-xl border border-zinc-800 bg-zinc-900/40 overflow-hidden">
          <div className="border-b border-zinc-800 px-5 py-3.5">
            <h3 className="text-sm font-semibold text-zinc-200">
              Live Simulated Nodes
            </h3>
          </div>
          <div className="grid grid-cols-1 gap-3 p-4 sm:grid-cols-2 lg:grid-cols-3">
            {status.nodes.map((node) => (
              <div
                key={node.index}
                className="rounded-lg border border-zinc-800 bg-zinc-950/70 p-4 space-y-2"
              >
                <div className="flex items-center justify-between">
                  <span className="text-sm font-semibold text-zinc-100">
                    sim-node-{node.index}
                  </span>
                  {node.reachable && (
                    <a
                      href={node.dashboard_url}
                      target="_blank"
                      rel="noreferrer"
                      className="inline-flex items-center gap-1 text-xs text-amber-400 hover:text-amber-300"
                    >
                      Dashboard
                      <ExternalLink className="h-3 w-3" />
                    </a>
                  )}
                </div>
                <div className="grid grid-cols-3 gap-2 text-xs text-zinc-400">
                  <div>
                    <div className="text-[10px] uppercase text-zinc-500">
                      Tip
                    </div>
                    <strong className="text-zinc-100">
                      {node.tip_height ?? "--"}
                    </strong>
                  </div>
                  <div>
                    <div className="text-[10px] uppercase text-zinc-500">
                      Peers
                    </div>
                    <strong className="inline-flex items-center gap-1 text-zinc-100">
                      <Wifi className="h-3 w-3 text-amber-400" />
                      {node.peer_count}
                    </strong>
                  </div>
                  <div>
                    <div className="text-[10px] uppercase text-zinc-500">
                      BTC Blocks
                    </div>
                    <strong className="text-emerald-300">
                      {node.found_blocks}
                    </strong>
                  </div>
                </div>
              </div>
            ))}
          </div>
        </div>
      )}

      {metricsText && (
        <div className="rounded-xl border border-zinc-800 bg-zinc-950 p-4">
          <div className="mb-2 text-xs font-semibold text-zinc-300">
            metrics.sh Output
          </div>
          <pre className="overflow-x-auto text-xs text-zinc-300 leading-5">
            {metricsText}
          </pre>
        </div>
      )}
    </div>
  );
}

function SimNumberInput({
  label,
  value,
  onChange,
}: {
  label: string;
  value: number;
  onChange: (value: number) => void;
}) {
  return (
    <label className="block space-y-1">
      <span className="text-[11px] font-medium text-zinc-400">{label}</span>
      <input
        type="number"
        value={value}
        onChange={(event) => onChange(Number(event.target.value) || 0)}
        className="w-full rounded-lg border border-zinc-800 bg-zinc-950 px-2.5 py-1.5 text-xs text-zinc-100 focus:border-amber-500 focus:outline-none"
      />
    </label>
  );
}
