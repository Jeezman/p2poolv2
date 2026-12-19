import { useCallback, useEffect, useState } from "react";
import { Play, Save, Square } from "lucide-react";
import { api, MinerStatus, NodeListEntry } from "../api/client";
import { LogViewer } from "../components/LogViewer";

export function MinerPage() {
  const [status, setStatus] = useState<MinerStatus | null>(null);
  const [nodes, setNodes] = useState<NodeListEntry[]>([]);
  const [poolUrl, setPoolUrl] = useState("docker.host.internal:3333");
  const [poolUser, setPoolUser] = useState("");
  const [threads, setThreads] = useState(4);
  const [duty, setDuty] = useState(100);
  const [busy, setBusy] = useState(false);
  const [feedback, setFeedback] = useState<{
    kind: "success" | "error";
    text: string;
  } | null>(null);

  const load = useCallback(async () => {
    try {
      const [minerRes, nodesRes] = await Promise.all([
        api.minerStatus(),
        api.listNodes(),
      ]);
      setStatus(minerRes);
      setNodes(nodesRes.nodes);
      setPoolUrl(minerRes.pool_url);
      setPoolUser(minerRes.pool_user);
      setThreads(minerRes.threads);
      setDuty(minerRes.duty);
    } catch (err) {
      setFeedback({
        kind: "error",
        text: err instanceof Error ? err.message : "Failed to load miner state",
      });
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  async function handleSave() {
    setBusy(true);
    setFeedback(null);
    try {
      const updated = await api.saveMinerConfig({
        pool_url: poolUrl,
        pool_user: poolUser,
        threads,
        duty,
      });
      setStatus(updated);
      setFeedback({
        kind: "success",
        text: "Updated docker/.env. Click Start / Recreate Miner to apply.",
      });
    } catch (err) {
      setFeedback({
        kind: "error",
        text: err instanceof Error ? err.message : "Failed to save miner env",
      });
    } finally {
      setBusy(false);
    }
  }

  async function handleStart() {
    setBusy(true);
    setFeedback(null);
    try {
      await api.saveMinerConfig({
        pool_url: poolUrl,
        pool_user: poolUser,
        threads,
        duty,
      });
      await api.startMiner();
      await load();
      setFeedback({
        kind: "success",
        text: "mujina_minerd started with updated configuration.",
      });
    } catch (err) {
      setFeedback({
        kind: "error",
        text: err instanceof Error ? err.message : "Failed to start miner",
      });
    } finally {
      setBusy(false);
    }
  }

  async function handleStop() {
    setBusy(true);
    setFeedback(null);
    try {
      await api.stopMiner();
      await load();
      setFeedback({ kind: "success", text: "mujina_minerd stopped." });
    } catch (err) {
      setFeedback({
        kind: "error",
        text: err instanceof Error ? err.message : "Failed to stop miner",
      });
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="space-y-6">
      <div>
        <h2 className="text-xl font-semibold text-zinc-100">
          CPU Miner (mujina_minerd)
        </h2>
        <p className="text-sm text-zinc-400">
          Configure and run the Docker CPU Stratum miner against any local
          P2Poolv2 node.
        </p>
      </div>

      {feedback && (
        <div
          className={`rounded-lg border px-4 py-3 text-sm ${
            feedback.kind === "success"
              ? "border-emerald-500/30 bg-emerald-500/10 text-emerald-200"
              : "border-red-500/30 bg-red-500/10 text-red-200"
          }`}
        >
          {feedback.text}
        </div>
      )}

      <div className="rounded-xl border border-zinc-800 bg-zinc-900/40 p-5 space-y-5">
        <div className="flex items-center justify-between border-b border-zinc-800 pb-4">
          <div className="text-sm text-zinc-300">
            Status:{" "}
            <strong
              className={
                status?.container_running
                  ? "text-emerald-400"
                  : "text-zinc-400"
              }
            >
              {status?.container_running ? "Running" : "Stopped"}
            </strong>
          </div>
          <div className="flex items-center gap-2">
            <button
              type="button"
              disabled={busy}
              onClick={() => void handleSave()}
              className="inline-flex items-center gap-1.5 rounded-lg border border-zinc-700 bg-zinc-800 px-3 py-1.5 text-xs font-medium text-zinc-200 hover:bg-zinc-700 disabled:opacity-50"
            >
              <Save className="h-3.5 w-3.5" />
              Save Env
            </button>
            <button
              type="button"
              disabled={busy}
              onClick={() => void handleStart()}
              className="inline-flex items-center gap-1.5 rounded-lg bg-emerald-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-emerald-500 disabled:opacity-50"
            >
              <Play className="h-3.5 w-3.5" />
              Start / Apply
            </button>
            <button
              type="button"
              disabled={busy || !status?.container_running}
              onClick={() => void handleStop()}
              className="inline-flex items-center gap-1.5 rounded-lg bg-red-600/80 px-3 py-1.5 text-xs font-medium text-white hover:bg-red-500 disabled:opacity-50"
            >
              <Square className="h-3.5 w-3.5" />
              Stop
            </button>
          </div>
        </div>

        <div className="grid grid-cols-1 gap-4 md:grid-cols-2">
          <label className="block space-y-1.5">
            <span className="text-xs font-medium text-zinc-400">
              Target Pool URL (MUJINA_POOL_URL)
            </span>
            <input
              type="text"
              value={poolUrl}
              onChange={(event) => setPoolUrl(event.target.value)}
              className="w-full rounded-lg border border-zinc-800 bg-zinc-950 px-3 py-2 text-xs text-zinc-100 focus:border-amber-500 focus:outline-none"
            />
            {nodes.length > 0 && (
              <div className="flex flex-wrap gap-1.5 pt-1">
                {nodes.map((node) => (
                  <button
                    key={node.id}
                    type="button"
                    onClick={() =>
                      setPoolUrl(`docker.host.internal:${node.stratum_port}`)
                    }
                    className="rounded border border-zinc-800 bg-zinc-900 px-2 py-0.5 text-[11px] text-zinc-400 hover:border-amber-500/40 hover:text-amber-300"
                  >
                    {node.id} (:{node.stratum_port})
                  </button>
                ))}
              </div>
            )}
          </label>

          <label className="block space-y-1.5">
            <span className="text-xs font-medium text-zinc-400">
              Bitcoin Payout Address (MUJINA_POOL_USER)
            </span>
            <input
              type="text"
              value={poolUser}
              onChange={(event) => setPoolUser(event.target.value)}
              placeholder="tb1q..."
              className="w-full rounded-lg border border-zinc-800 bg-zinc-950 px-3 py-2 text-xs text-zinc-100 focus:border-amber-500 focus:outline-none"
            />
          </label>

          <label className="block space-y-1.5">
            <span className="text-xs font-medium text-zinc-400">
              CPU Threads (1-64)
            </span>
            <input
              type="number"
              min={1}
              max={64}
              value={threads}
              onChange={(event) => setThreads(Number(event.target.value) || 1)}
              className="w-full rounded-lg border border-zinc-800 bg-zinc-950 px-3 py-2 text-xs text-zinc-100 focus:border-amber-500 focus:outline-none"
            />
          </label>

          <label className="block space-y-1.5">
            <span className="text-xs font-medium text-zinc-400">
              Duty Cycle % (1-100)
            </span>
            <input
              type="number"
              min={1}
              max={100}
              value={duty}
              onChange={(event) => setDuty(Number(event.target.value) || 100)}
              className="w-full rounded-lg border border-zinc-800 bg-zinc-950 px-3 py-2 text-xs text-zinc-100 focus:border-amber-500 focus:outline-none"
            />
          </label>
        </div>
      </div>

      <LogViewer
        wsPath="/ws/logs/docker/mujina_minerd"
        title="Docker Logs: mujina_minerd"
      />
    </div>
  );
}
