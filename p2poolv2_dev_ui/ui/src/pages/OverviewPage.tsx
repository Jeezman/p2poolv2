import { useCallback, useEffect, useState } from "react";
import {
  ExternalLink,
  Play,
  RefreshCw,
  RotateCcw,
  Square,
  Wifi,
} from "lucide-react";
import {
  api,
  BitcoindStatus,
  ClusterOverview,
  MinerStatus,
} from "../api/client";

interface OverviewPageProps {
  onNavigateNodes: () => void;
}

export function OverviewPage({ onNavigateNodes }: OverviewPageProps) {
  const [overview, setOverview] = useState<ClusterOverview | null>(null);
  const [bitcoind, setBitcoind] = useState<BitcoindStatus | null>(null);
  const [miner, setMiner] = useState<MinerStatus | null>(null);
  const [busyNode, setBusyNode] = useState<string | null>(null);
  const [refreshing, setRefreshing] = useState(false);
  const [lastUpdated, setLastUpdated] = useState<Date | null>(null);
  const [error, setError] = useState<string | null>(null);

  const refresh = useCallback(async (manual = false) => {
    if (manual) {
      setRefreshing(true);
    }
    const startedAt = Date.now();
    try {
      const [clusterRes, btcRes, minerRes] = await Promise.all([
        api.clusterOverview(),
        api.bitcoindStatus(),
        api.minerStatus(),
      ]);
      setOverview(clusterRes);
      setBitcoind(btcRes);
      setMiner(minerRes);
      setLastUpdated(new Date());
      setError(null);
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to load overview");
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
    }, 4000);
    return () => window.clearInterval(timer);
  }, [refresh]);

  async function handleNodeAction(
    nodeId: string,
    action: "start" | "stop" | "restart",
  ) {
    setBusyNode(nodeId);
    setError(null);
    try {
      if (action === "start") {
        await api.startNode(nodeId);
      } else if (action === "stop") {
        await api.stopNode(nodeId);
      } else {
        await api.restartNode(nodeId);
      }
      await refresh();
    } catch (err) {
      setError(err instanceof Error ? err.message : "Node action failed");
    } finally {
      setBusyNode(null);
    }
  }

  return (
    <div className="space-y-6">
      <div className="flex items-center justify-between">
        <div>
          <h2 className="text-xl font-semibold text-zinc-100">
            Cluster Overview
          </h2>
          <p className="text-sm text-zinc-400">
            Live status of Bitcoin Core, CPU miner, and all managed P2Poolv2
            nodes.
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

      {error && (
        <div className="rounded-lg border border-red-500/30 bg-red-500/10 px-4 py-3 text-sm text-red-200">
          {error}
        </div>
      )}

      <div className="grid grid-cols-1 gap-4 md:grid-cols-3">
        <div className="rounded-xl border border-zinc-800 bg-zinc-900/50 p-4">
          <div className="flex items-center justify-between">
            <span className="text-xs font-medium uppercase tracking-wider text-zinc-400">
              Bitcoin Core
            </span>
            <StatusBadge
              active={Boolean(bitcoind?.rpc_reachable)}
              activeText={bitcoind?.chain ?? "Online"}
              inactiveText={
                bitcoind?.container_running ? "Starting" : "Offline"
              }
            />
          </div>
          <div className="mt-3 text-2xl font-semibold text-zinc-100">
            {bitcoind?.blocks !== null && bitcoind?.blocks !== undefined
              ? `Height ${bitcoind.blocks}`
              : "--"}
          </div>
          <div className="mt-1 text-xs text-zinc-400">
            {bitcoind?.initial_block_download === true ? (
              <span className="text-amber-400">
                In Initial Block Download (mine 1 signet block)
              </span>
            ) : bitcoind?.initial_block_download === false ? (
              <span className="text-emerald-400">Synced (IBD false)</span>
            ) : (
              "RPC unreachable"
            )}
          </div>
        </div>

        <div className="rounded-xl border border-zinc-800 bg-zinc-900/50 p-4">
          <div className="flex items-center justify-between">
            <span className="text-xs font-medium uppercase tracking-wider text-zinc-400">
              CPU Miner (mujina)
            </span>
            <StatusBadge
              active={Boolean(miner?.container_running)}
              activeText="Mining"
              inactiveText="Stopped"
            />
          </div>
          <div className="mt-3 text-2xl font-semibold text-zinc-100">
            {miner ? `${miner.threads} thread${miner.threads > 1 ? "s" : ""}` : "--"}
          </div>
          <div className="mt-1 truncate text-xs text-zinc-400">
            Pool: <code className="text-zinc-300">{miner?.pool_url ?? "--"}</code>
          </div>
        </div>

        <div className="rounded-xl border border-zinc-800 bg-zinc-900/50 p-4">
          <div className="flex items-center justify-between">
            <span className="text-xs font-medium uppercase tracking-wider text-zinc-400">
              P2Poolv2 Nodes
            </span>
            <button
              type="button"
              onClick={onNavigateNodes}
              className="text-xs text-amber-400 hover:text-amber-300"
            >
              Manage
            </button>
          </div>
          <div className="mt-3 text-2xl font-semibold text-zinc-100">
            {overview
              ? `${overview.nodes.filter((node) => node.reachable || node.process_status.running).length} / ${overview.nodes.length}`
              : "--"}
          </div>
          <div className="mt-1 text-xs text-zinc-400">
            Active / configured nodes
          </div>
        </div>
      </div>

      <div className="rounded-xl border border-zinc-800 bg-zinc-900/40 overflow-hidden">
        <div className="border-b border-zinc-800 px-5 py-3.5">
          <h3 className="text-sm font-semibold text-zinc-200">
            Managed Nodes & Live Share Chain
          </h3>
        </div>
        <div className="divide-y divide-zinc-800/80">
          {!overview || overview.nodes.length === 0 ? (
            <div className="p-6 text-sm text-zinc-500">
              No node configs found. Open Nodes & Configs to add one.
            </div>
          ) : (
            overview.nodes.map((node) => {
              const peerCount = Array.isArray(node.peers)
                ? node.peers.length
                : 0;
              const isBusy = busyNode === node.id;
              return (
                <div
                  key={node.id}
                  className="flex flex-col gap-4 p-5 lg:flex-row lg:items-center lg:justify-between"
                >
                  <div className="space-y-1.5">
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="text-sm font-semibold text-zinc-100">
                        {node.id}
                      </span>
                      <code className="rounded bg-zinc-900 px-1.5 py-0.5 text-xs text-zinc-400">
                        {node.filename}
                      </code>
                      <StatusBadge
                        active={node.reachable || node.process_status.running}
                        activeText={
                          node.reachable ? "API Reachable" : "Starting"
                        }
                        inactiveText="Stopped"
                      />
                      <span className="rounded-full border border-zinc-700 px-2 py-0.5 text-[11px] text-zinc-300">
                        {node.network}
                      </span>
                    </div>
                    <div className="flex flex-wrap gap-x-5 gap-y-1 text-xs text-zinc-400">
                      <span>
                        Tip Height:{" "}
                        <strong className="text-zinc-200">
                          {node.chain_info?.chain_tip_height ?? "--"}
                        </strong>
                      </span>
                      <span className="inline-flex items-center gap-1">
                        <Wifi className="h-3 w-3 text-amber-400" />
                        Peers:{" "}
                        <strong className="text-zinc-200">{peerCount}</strong>
                      </span>
                      <span>
                        P2P:{" "}
                        <code className="text-zinc-300">
                          {node.listen_address}
                        </code>
                      </span>
                      <span>
                        Stratum:{" "}
                        <code className="text-zinc-300">
                          :{node.stratum_port}
                        </code>
                      </span>
                    </div>
                  </div>

                  <div className="flex flex-wrap items-center gap-2">
                    {!node.process_status.running ? (
                      <button
                        type="button"
                        disabled={isBusy}
                        onClick={() => void handleNodeAction(node.id, "start")}
                        className="inline-flex items-center gap-1.5 rounded-lg bg-emerald-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-emerald-500 disabled:opacity-50"
                      >
                        <Play className="h-3.5 w-3.5" />
                        Start
                      </button>
                    ) : (
                      <>
                        <button
                          type="button"
                          disabled={isBusy}
                          onClick={() =>
                            void handleNodeAction(node.id, "restart")
                          }
                          className="inline-flex items-center gap-1.5 rounded-lg border border-zinc-700 bg-zinc-800 px-3 py-1.5 text-xs font-medium text-zinc-200 hover:bg-zinc-700 disabled:opacity-50"
                        >
                          <RotateCcw className="h-3.5 w-3.5" />
                          Restart
                        </button>
                        <button
                          type="button"
                          disabled={isBusy}
                          onClick={() => void handleNodeAction(node.id, "stop")}
                          className="inline-flex items-center gap-1.5 rounded-lg bg-red-600/80 px-3 py-1.5 text-xs font-medium text-white hover:bg-red-500 disabled:opacity-50"
                        >
                          <Square className="h-3.5 w-3.5" />
                          Stop
                        </button>
                      </>
                    )}
                    {node.reachable && (
                      <a
                        href={node.dashboard_url}
                        target="_blank"
                        rel="noreferrer"
                        className="inline-flex items-center gap-1.5 rounded-lg border border-amber-500/30 bg-amber-500/10 px-3 py-1.5 text-xs font-medium text-amber-300 hover:bg-amber-500/20"
                      >
                        Dashboard
                        <ExternalLink className="h-3 w-3" />
                      </a>
                    )}
                  </div>
                </div>
              );
            })
          )}
        </div>
      </div>
    </div>
  );
}

function StatusBadge({
  active,
  activeText,
  inactiveText,
}: {
  active: boolean;
  activeText: string;
  inactiveText: string;
}) {
  return (
    <span
      className={`inline-flex items-center gap-1.5 rounded-full px-2.5 py-0.5 text-[11px] font-medium ${
        active
          ? "bg-emerald-500/15 text-emerald-300 border border-emerald-500/25"
          : "bg-zinc-800 text-zinc-400 border border-zinc-700"
      }`}
    >
      <span
        className={`h-1.5 w-1.5 rounded-full ${
          active ? "bg-emerald-400" : "bg-zinc-500"
        }`}
      />
      {active ? activeText : inactiveText}
    </span>
  );
}
