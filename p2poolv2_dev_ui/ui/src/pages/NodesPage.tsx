import { useCallback, useEffect, useState } from "react";
import {
  AlertTriangle,
  Play,
  Plus,
  RotateCcw,
  Save,
  Square,
  Trash2,
} from "lucide-react";
import {
  api,
  EditableNodeConfig,
  NodeConfigDetail,
  NodeListEntry,
} from "../api/client";
import { LogViewer } from "../components/LogViewer";

export function NodesPage() {
  const [nodes, setNodes] = useState<NodeListEntry[]>([]);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [detail, setDetail] = useState<NodeConfigDetail | null>(null);
  const [form, setForm] = useState<EditableNodeConfig | null>(null);
  const [rawToml, setRawToml] = useState("");
  const [editorMode, setEditorMode] = useState<"structured" | "raw">(
    "structured",
  );
  const [saving, setSaving] = useState(false);
  const [busyAction, setBusyAction] = useState(false);
  const [feedback, setFeedback] = useState<{
    kind: "success" | "error";
    text: string;
  } | null>(null);

  const loadNodes = useCallback(async () => {
    const response = await api.listNodes();
    setNodes(response.nodes);
    setSelectedId((current) => {
      if (current && response.nodes.some((item) => item.id === current)) {
        return current;
      }
      return response.nodes[0]?.id ?? null;
    });
  }, []);

  const loadDetail = useCallback(async (nodeId: string) => {
    const configDetail = await api.getNodeConfig(nodeId);
    setDetail(configDetail);
    setForm(configDetail.editable);
    setRawToml(configDetail.raw_toml);
  }, []);

  useEffect(() => {
    void loadNodes();
    const timer = window.setInterval(() => {
      void loadNodes();
    }, 5000);
    return () => window.clearInterval(timer);
  }, [loadNodes]);

  useEffect(() => {
    if (selectedId) {
      void loadDetail(selectedId);
    }
  }, [selectedId, loadDetail]);

  const selectedEntry = nodes.find((node) => node.id === selectedId) ?? null;

  async function handleAddNode() {
    setBusyAction(true);
    setFeedback(null);
    try {
      const created = await api.createNode({});
      await loadNodes();
      setSelectedId(created.summary.id);
      setFeedback({
        kind: "success",
        text: `Created ${created.summary.filename} with auto-assigned ports and peer wiring.`,
      });
    } catch (err) {
      setFeedback({
        kind: "error",
        text: err instanceof Error ? err.message : "Failed to create node",
      });
    } finally {
      setBusyAction(false);
    }
  }

  async function handleSave() {
    if (!selectedId || !form) return;
    setSaving(true);
    setFeedback(null);
    try {
      const updated =
        editorMode === "structured"
          ? await api.saveStructuredConfig(selectedId, form)
          : await api.saveRawConfig(selectedId, rawToml);
      setDetail(updated);
      setForm(updated.editable);
      setRawToml(updated.raw_toml);
      await loadNodes();
      setFeedback({
        kind: "success",
        text: `Validated and saved ${updated.summary.filename}. Restart the node to apply changes.`,
      });
    } catch (err) {
      setFeedback({
        kind: "error",
        text: err instanceof Error ? err.message : "Failed to save config",
      });
    } finally {
      setSaving(false);
    }
  }

  async function handleProcessAction(action: "start" | "stop" | "restart") {
    if (!selectedId) return;
    setBusyAction(true);
    setFeedback(null);
    try {
      if (action === "start") {
        await api.startNode(selectedId);
      } else if (action === "stop") {
        await api.stopNode(selectedId);
      } else {
        await api.restartNode(selectedId);
      }
      await loadNodes();
      setFeedback({
        kind: "success",
        text: `Node '${selectedId}' ${action} succeeded.`,
      });
    } catch (err) {
      setFeedback({
        kind: "error",
        text: err instanceof Error ? err.message : "Process action failed",
      });
    } finally {
      setBusyAction(false);
    }
  }

  async function handleDeleteNode() {
    if (!selectedId) return;
    setBusyAction(true);
    setFeedback(null);
    try {
      await api.deleteNode(selectedId);
      setSelectedId(null);
      await loadNodes();
      setFeedback({
        kind: "success",
        text: `Deleted node config '${selectedId}'.`,
      });
    } catch (err) {
      setFeedback({
        kind: "error",
        text: err instanceof Error ? err.message : "Failed to delete node",
      });
    } finally {
      setBusyAction(false);
    }
  }

  return (
    <div className="space-y-6">
      <div className="flex items-center justify-between">
        <div>
          <h2 className="text-xl font-semibold text-zinc-100">
            Nodes & Configurations
          </h2>
          <p className="text-sm text-zinc-400">
            Edit configs with live validation against{" "}
            <code className="text-zinc-300">p2poolv2_config</code>, clone new
            nodes with auto-assigned ports, and stream logs.
          </p>
        </div>
        <button
          type="button"
          disabled={busyAction}
          onClick={() => void handleAddNode()}
          className="inline-flex items-center gap-2 rounded-lg bg-amber-500 px-3.5 py-2 text-xs font-semibold text-zinc-950 hover:bg-amber-400 disabled:opacity-50"
        >
          <Plus className="h-4 w-4" />
          Add Node
        </button>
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

      <div className="grid grid-cols-1 gap-6 lg:grid-cols-12">
        <div className="space-y-2 lg:col-span-3">
          {nodes.map((node) => {
            const active = node.id === selectedId;
            return (
              <button
                key={node.id}
                type="button"
                onClick={() => setSelectedId(node.id)}
                className={`w-full rounded-xl border p-3.5 text-left transition ${
                  active
                    ? "border-amber-500/40 bg-amber-500/10"
                    : "border-zinc-800 bg-zinc-900/40 hover:border-zinc-700"
                }`}
              >
                <div className="flex items-center justify-between">
                  <span className="text-sm font-semibold text-zinc-100">
                    {node.id}
                  </span>
                  <span
                    className={`h-2 w-2 rounded-full ${
                      node.status.running ? "bg-emerald-400" : "bg-zinc-600"
                    }`}
                  />
                </div>
                <div className="mt-1 text-xs text-zinc-400">
                  {node.filename}
                </div>
                <div className="mt-2 flex flex-wrap gap-1.5 text-[11px] text-zinc-400">
                  <span className="rounded bg-zinc-900 px-1.5 py-0.5">
                    P2P :{node.p2p_port ?? "?"}
                  </span>
                  <span className="rounded bg-zinc-900 px-1.5 py-0.5">
                    Stratum :{node.stratum_port}
                  </span>
                  <span className="rounded bg-zinc-900 px-1.5 py-0.5">
                    API :{node.api_port}
                  </span>
                </div>
                {node.warnings.length > 0 && (
                  <div className="mt-2 flex items-center gap-1 text-[11px] text-amber-400">
                    <AlertTriangle className="h-3 w-3 shrink-0" />
                    <span>{node.warnings.length} collision warning(s)</span>
                  </div>
                )}
              </button>
            );
          })}
        </div>

        <div className="space-y-5 lg:col-span-9">
          {detail && form && selectedEntry ? (
            <>
              <div className="rounded-xl border border-zinc-800 bg-zinc-900/40 p-5 space-y-4">
                <div className="flex flex-wrap items-center justify-between gap-3 border-b border-zinc-800 pb-4">
                  <div>
                    <h3 className="text-base font-semibold text-zinc-100">
                      {detail.summary.filename}
                    </h3>
                    <p className="text-xs text-zinc-400">
                      {selectedEntry.status.running
                        ? `Running (PID ${selectedEntry.status.pid ?? "?"})`
                        : "Stopped"}
                    </p>
                  </div>
                  <div className="flex flex-wrap items-center gap-2">
                    {!selectedEntry.status.running ? (
                      <button
                        type="button"
                        disabled={busyAction}
                        onClick={() => void handleProcessAction("start")}
                        className="inline-flex items-center gap-1.5 rounded-lg bg-emerald-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-emerald-500 disabled:opacity-50"
                      >
                        <Play className="h-3.5 w-3.5" />
                        Start
                      </button>
                    ) : (
                      <>
                        <button
                          type="button"
                          disabled={busyAction}
                          onClick={() => void handleProcessAction("restart")}
                          className="inline-flex items-center gap-1.5 rounded-lg border border-zinc-700 bg-zinc-800 px-3 py-1.5 text-xs font-medium text-zinc-200 hover:bg-zinc-700 disabled:opacity-50"
                        >
                          <RotateCcw className="h-3.5 w-3.5" />
                          Restart
                        </button>
                        <button
                          type="button"
                          disabled={busyAction}
                          onClick={() => void handleProcessAction("stop")}
                          className="inline-flex items-center gap-1.5 rounded-lg bg-red-600/80 px-3 py-1.5 text-xs font-medium text-white hover:bg-red-500 disabled:opacity-50"
                        >
                          <Square className="h-3.5 w-3.5" />
                          Stop
                        </button>
                      </>
                    )}
                    {!detail.summary.is_primary && (
                      <button
                        type="button"
                        disabled={busyAction || selectedEntry.status.running}
                        onClick={() => void handleDeleteNode()}
                        className="inline-flex items-center gap-1.5 rounded-lg border border-red-500/30 bg-red-500/10 px-3 py-1.5 text-xs font-medium text-red-300 hover:bg-red-500/20 disabled:opacity-40"
                      >
                        <Trash2 className="h-3.5 w-3.5" />
                        Delete
                      </button>
                    )}
                  </div>
                </div>

                {detail.summary.warnings.length > 0 && (
                  <div className="rounded-lg border border-amber-500/30 bg-amber-500/10 p-3 text-xs text-amber-200 space-y-1">
                    {detail.summary.warnings.map((warning, index) => (
                      <div key={index} className="flex items-center gap-2">
                        <AlertTriangle className="h-3.5 w-3.5 shrink-0" />
                        <span>{warning}</span>
                      </div>
                    ))}
                  </div>
                )}

                <div className="flex items-center justify-between">
                  <div className="inline-flex rounded-lg border border-zinc-800 bg-zinc-950 p-1 text-xs">
                    <button
                      type="button"
                      onClick={() => setEditorMode("structured")}
                      className={`rounded-md px-3 py-1 font-medium ${
                        editorMode === "structured"
                          ? "bg-zinc-800 text-zinc-100"
                          : "text-zinc-400 hover:text-zinc-200"
                      }`}
                    >
                      Structured Form
                    </button>
                    <button
                      type="button"
                      onClick={() => setEditorMode("raw")}
                      className={`rounded-md px-3 py-1 font-medium ${
                        editorMode === "raw"
                          ? "bg-zinc-800 text-zinc-100"
                          : "text-zinc-400 hover:text-zinc-200"
                      }`}
                    >
                      Raw TOML
                    </button>
                  </div>

                  <button
                    type="button"
                    disabled={saving}
                    onClick={() => void handleSave()}
                    className="inline-flex items-center gap-1.5 rounded-lg bg-amber-500 px-3.5 py-1.5 text-xs font-semibold text-zinc-950 hover:bg-amber-400 disabled:opacity-50"
                  >
                    <Save className="h-3.5 w-3.5" />
                    {saving ? "Validating & Saving..." : "Save Config"}
                  </button>
                </div>

                {editorMode === "structured" ? (
                  <div className="grid grid-cols-1 gap-4 md:grid-cols-2">
                    <Field
                      label="P2P Listen Address"
                      value={form.listen_address}
                      onChange={(value) =>
                        setForm({ ...form, listen_address: value })
                      }
                    />
                    <Field
                      label="Dial Peers (comma-separated multiaddrs)"
                      value={form.dial_peers.join(", ")}
                      onChange={(value) =>
                        setForm({
                          ...form,
                          dial_peers: value
                            .split(",")
                            .map((item) => item.trim())
                            .filter(Boolean),
                        })
                      }
                    />
                    <Field
                      label="Share Chain Miner Address (sp2pool1...)"
                      value={form.miner_address ?? ""}
                      onChange={(value) =>
                        setForm({
                          ...form,
                          miner_address: value.trim() ? value : null,
                        })
                      }
                    />
                    <Field
                      label="Network"
                      value={form.network}
                      onChange={(value) => setForm({ ...form, network: value })}
                    />
                    <NumberField
                      label="Stratum Port"
                      value={form.stratum_port}
                      onChange={(value) =>
                        setForm({ ...form, stratum_port: value })
                      }
                    />
                    <NumberField
                      label="API Port"
                      value={form.api_port}
                      onChange={(value) =>
                        setForm({ ...form, api_port: value })
                      }
                    />
                    <NumberField
                      label="Start Difficulty"
                      value={form.start_difficulty}
                      onChange={(value) =>
                        setForm({ ...form, start_difficulty: value })
                      }
                    />
                    <NumberField
                      label="Minimum Difficulty"
                      value={form.minimum_difficulty}
                      onChange={(value) =>
                        setForm({ ...form, minimum_difficulty: value })
                      }
                    />
                    <Field
                      label="Store Path"
                      value={form.store_path}
                      onChange={(value) =>
                        setForm({ ...form, store_path: value })
                      }
                    />
                    <Field
                      label="Bitcoin RPC URL"
                      value={form.bitcoinrpc_url}
                      onChange={(value) =>
                        setForm({ ...form, bitcoinrpc_url: value })
                      }
                    />
                    <Field
                      label="Log File"
                      value={form.log_file ?? ""}
                      onChange={(value) =>
                        setForm({
                          ...form,
                          log_file: value.trim() ? value : null,
                        })
                      }
                    />
                    <Field
                      label="Stats Directory"
                      value={form.stats_dir ?? ""}
                      onChange={(value) =>
                        setForm({
                          ...form,
                          stats_dir: value.trim() ? value : null,
                        })
                      }
                    />
                    <div className="flex items-center gap-6 md:col-span-2 pt-1">
                      <label className="flex cursor-pointer items-center gap-2 text-xs text-zinc-300">
                        <input
                          type="checkbox"
                          checked={form.wait_for_chain_sync}
                          onChange={(event) =>
                            setForm({
                              ...form,
                              wait_for_chain_sync: event.target.checked,
                            })
                          }
                          className="accent-amber-500"
                        />
                        Wait for chain sync before accepting Stratum miners
                      </label>
                      <label className="flex cursor-pointer items-center gap-2 text-xs text-zinc-300">
                        <input
                          type="checkbox"
                          checked={form.electrum_enabled}
                          onChange={(event) =>
                            setForm({
                              ...form,
                              electrum_enabled: event.target.checked,
                            })
                          }
                          className="accent-amber-500"
                        />
                        Enable Electrum Server (port {form.electrum_port})
                      </label>
                    </div>
                  </div>
                ) : (
                  <textarea
                    value={rawToml}
                    onChange={(event) => setRawToml(event.target.value)}
                    rows={18}
                    spellCheck={false}
                    className="w-full rounded-lg border border-zinc-800 bg-zinc-950 p-3 font-mono text-xs text-zinc-200 focus:border-amber-500 focus:outline-none"
                  />
                )}
              </div>

              <LogViewer
                wsPath={`/ws/logs/node/${encodeURIComponent(detail.summary.id)}`}
                title={`Live Logs: ${detail.summary.id}`}
              />
            </>
          ) : (
            <div className="rounded-xl border border-zinc-800 bg-zinc-900/40 p-6 min-h-[28rem] flex items-center justify-center text-sm text-zinc-500">
              Loading node configuration...
            </div>
          )}
        </div>
      </div>
    </div>
  );
}

function Field({
  label,
  value,
  onChange,
}: {
  label: string;
  value: string;
  onChange: (value: string) => void;
}) {
  return (
    <label className="block space-y-1.5">
      <span className="text-xs font-medium text-zinc-400">{label}</span>
      <input
        type="text"
        value={value}
        onChange={(event) => onChange(event.target.value)}
        className="w-full rounded-lg border border-zinc-800 bg-zinc-950 px-3 py-2 text-xs text-zinc-100 focus:border-amber-500 focus:outline-none"
      />
    </label>
  );
}

function NumberField({
  label,
  value,
  onChange,
}: {
  label: string;
  value: number;
  onChange: (value: number) => void;
}) {
  return (
    <label className="block space-y-1.5">
      <span className="text-xs font-medium text-zinc-400">{label}</span>
      <input
        type="number"
        value={value}
        onChange={(event) => onChange(Number(event.target.value) || 0)}
        className="w-full rounded-lg border border-zinc-800 bg-zinc-950 px-3 py-2 text-xs text-zinc-100 focus:border-amber-500 focus:outline-none"
      />
    </label>
  );
}
