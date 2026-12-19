import { useCallback, useEffect, useState } from "react";
import { Hammer, Play, RefreshCw, Square } from "lucide-react";
import { api, BitcoindStatus } from "../api/client";
import { LogViewer } from "../components/LogViewer";

export function BitcoinPage() {
  const [status, setStatus] = useState<BitcoindStatus | null>(null);
  const [busy, setBusy] = useState(false);
  const [refreshing, setRefreshing] = useState(false);
  const [lastUpdated, setLastUpdated] = useState<Date | null>(null);
  const [message, setMessage] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  const refresh = useCallback(async (manual = false) => {
    if (manual) {
      setRefreshing(true);
    }
    const startedAt = Date.now();
    try {
      const next = await api.bitcoindStatus();
      setStatus(next);
      setLastUpdated(new Date());
    } catch (err) {
      setError(
        err instanceof Error ? err.message : "Failed to fetch bitcoind status",
      );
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
    }, 5000);
    return () => window.clearInterval(timer);
  }, [refresh]);

  async function runAction(action: () => Promise<string>) {
    setBusy(true);
    setError(null);
    setMessage(null);
    try {
      const output = await action();
      setMessage(output || "Done.");
      await refresh();
    } catch (err) {
      setError(err instanceof Error ? err.message : "Operation failed");
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="space-y-6">
      <div className="flex items-center justify-between">
        <div>
          <h2 className="text-xl font-semibold text-zinc-100">
            Bitcoin Core (Docker)
          </h2>
          <p className="text-sm text-zinc-400">
            Manage the local signet/testnet{" "}
            <code className="text-zinc-300">bitcoind</code> container and clear
            IBD with a fresh signet block.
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

      {message && (
        <div className="rounded-lg border border-emerald-500/30 bg-emerald-500/10 px-4 py-3 text-xs font-mono whitespace-pre-wrap text-emerald-200">
          {message}
        </div>
      )}
      {error && (
        <div className="rounded-lg border border-red-500/30 bg-red-500/10 px-4 py-3 text-sm text-red-200">
          {error}
        </div>
      )}

      <div className="rounded-xl border border-zinc-800 bg-zinc-900/40 p-5 space-y-5">
        <div className="grid grid-cols-2 gap-4 md:grid-cols-4">
          <Metric
            label="Container"
            value={status?.container_running ? "Running" : "Stopped"}
          />
          <Metric label="Chain" value={status?.chain ?? "--"} />
          <Metric
            label="Block Height"
            value={
              status?.blocks !== null && status?.blocks !== undefined
                ? String(status.blocks)
                : "--"
            }
          />
          <Metric
            label="Initial Block Download"
            value={
              status?.initial_block_download === null ||
              status?.initial_block_download === undefined
                ? "--"
                : status.initial_block_download
                  ? "True (Needs Block)"
                  : "False (Ready)"
            }
          />
        </div>

        <div className="flex flex-wrap items-center gap-3 border-t border-zinc-800 pt-4">
          <button
            type="button"
            disabled={busy}
            onClick={() =>
              void runAction(async () => (await api.startBitcoind()).message)
            }
            className="inline-flex items-center gap-2 rounded-lg bg-emerald-600 px-3.5 py-2 text-xs font-medium text-white hover:bg-emerald-500 disabled:opacity-50"
          >
            <Play className="h-3.5 w-3.5" />
            Start bitcoind
          </button>
          <button
            type="button"
            disabled={busy}
            onClick={() =>
              void runAction(async () => (await api.stopBitcoind()).message)
            }
            className="inline-flex items-center gap-2 rounded-lg bg-red-600/80 px-3.5 py-2 text-xs font-medium text-white hover:bg-red-500 disabled:opacity-50"
          >
            <Square className="h-3.5 w-3.5" />
            Stop bitcoind
          </button>
          <button
            type="button"
            disabled={busy || !status?.container_running}
            onClick={() =>
              void runAction(async () => {
                const res = await api.mineBitcoindBlock();
                setStatus(res.status);
                return res.stdout;
              })
            }
            className="inline-flex items-center gap-2 rounded-lg bg-amber-500 px-3.5 py-2 text-xs font-semibold text-zinc-950 hover:bg-amber-400 disabled:opacity-50"
          >
            <Hammer className="h-3.5 w-3.5" />
            Mine 1 Fresh Signet Block (Clear IBD)
          </button>
        </div>
      </div>

      <LogViewer
        wsPath="/ws/logs/docker/bitcoind"
        title="Docker Logs: bitcoind"
      />
    </div>
  );
}

function Metric({ label, value }: { label: string; value: string }) {
  return (
    <div className="rounded-lg border border-zinc-800/80 bg-zinc-950/60 p-3">
      <div className="text-[11px] uppercase tracking-wider text-zinc-500">
        {label}
      </div>
      <div className="mt-1 text-sm font-semibold text-zinc-100">{value}</div>
    </div>
  );
}
