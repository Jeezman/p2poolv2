import { useEffect, useState } from "react";
import { Check, Copy, KeyRound, Sparkles } from "lucide-react";
import { api, DerivedShareAddress, NodeListEntry } from "../api/client";

const NETWORKS = ["signet", "testnet4", "testnet5", "regtest", "main"] as const;

export function AddressPage() {
  const [network, setNetwork] = useState<string>("signet");
  const [label, setLabel] = useState("p2pool");
  const [derived, setDerived] = useState<DerivedShareAddress | null>(null);
  const [witnessHex, setWitnessHex] = useState("");
  const [encodedResult, setEncodedResult] = useState<string | null>(null);
  const [nodes, setNodes] = useState<NodeListEntry[]>([]);
  const [targetNodeId, setTargetNodeId] = useState<string>("");
  const [copied, setCopied] = useState(false);
  const [busy, setBusy] = useState(false);
  const [feedback, setFeedback] = useState<{
    kind: "success" | "error";
    text: string;
  } | null>(null);

  useEffect(() => {
    void api.listNodes().then((res) => {
      setNodes(res.nodes);
      if (res.nodes[0]) {
        setTargetNodeId(res.nodes[0].id);
      }
    });
  }, []);

  async function handleDerive() {
    setBusy(true);
    setFeedback(null);
    try {
      const result = await api.deriveAddress(network, label);
      setDerived(result);
    } catch (err) {
      setFeedback({
        kind: "error",
        text: err instanceof Error ? err.message : "Failed to derive address",
      });
    } finally {
      setBusy(false);
    }
  }

  async function handleEncode() {
    setBusy(true);
    setFeedback(null);
    try {
      const res = await api.encodeAddress(witnessHex, network);
      setEncodedResult(res.share_address);
    } catch (err) {
      setFeedback({
        kind: "error",
        text: err instanceof Error ? err.message : "Encoding failed",
      });
    } finally {
      setBusy(false);
    }
  }

  async function applyToNode(shareAddress: string) {
    if (!targetNodeId) return;
    setBusy(true);
    setFeedback(null);
    try {
      const detail = await api.getNodeConfig(targetNodeId);
      await api.saveStructuredConfig(targetNodeId, {
        ...detail.editable,
        miner_address: shareAddress,
      });
      setFeedback({
        kind: "success",
        text: `Applied miner_address to ${detail.summary.filename}.`,
      });
    } catch (err) {
      setFeedback({
        kind: "error",
        text: err instanceof Error ? err.message : "Failed to update config",
      });
    } finally {
      setBusy(false);
    }
  }

  async function copyText(text: string) {
    await navigator.clipboard.writeText(text);
    setCopied(true);
    window.setTimeout(() => setCopied(false), 1500);
  }

  return (
    <div className="space-y-6">
      <div>
        <h2 className="text-xl font-semibold text-zinc-100">
          Share-Chain Address Helper
        </h2>
        <p className="text-sm text-zinc-400">
          Encode a 32-byte Taproot output key into a P2Poolv2 share-chain
          address using <code className="text-zinc-300">p2poolv2_wallet</code>.
          No private keys are ever generated or handled here.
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

      <div className="rounded-xl border border-zinc-800 bg-zinc-900/40 p-5 space-y-4">
        <div className="flex items-center gap-2 text-sm font-semibold text-zinc-200">
          <Sparkles className="h-4 w-4 text-amber-400" />
          Derive from Docker bitcoind Wallet
        </div>

        <div className="grid grid-cols-1 gap-4 md:grid-cols-3">
          <label className="block space-y-1.5">
            <span className="text-xs font-medium text-zinc-400">Network</span>
            <select
              value={network}
              onChange={(event) => setNetwork(event.target.value)}
              className="w-full rounded-lg border border-zinc-800 bg-zinc-950 px-3 py-2 text-xs text-zinc-100 focus:border-amber-500 focus:outline-none"
            >
              {NETWORKS.map((net) => (
                <option key={net} value={net}>
                  {net}
                </option>
              ))}
            </select>
          </label>

          <label className="block space-y-1.5">
            <span className="text-xs font-medium text-zinc-400">
              Wallet Label (single token)
            </span>
            <input
              type="text"
              value={label}
              onChange={(event) => setLabel(event.target.value)}
              className="w-full rounded-lg border border-zinc-800 bg-zinc-950 px-3 py-2 text-xs text-zinc-100 focus:border-amber-500 focus:outline-none"
            />
          </label>

          <div className="flex items-end">
            <button
              type="button"
              disabled={busy}
              onClick={() => void handleDerive()}
              className="w-full rounded-lg bg-amber-500 px-4 py-2 text-xs font-semibold text-zinc-950 hover:bg-amber-400 disabled:opacity-50"
            >
              Derive New Share Address
            </button>
          </div>
        </div>

        {derived && (
          <div className="rounded-lg border border-zinc-800 bg-zinc-950 p-4 space-y-2 text-xs">
            <div>
              <span className="text-zinc-500">Share Address:</span>
              <div className="mt-1 flex items-center justify-between gap-2">
                <code className="break-all text-amber-300">
                  {derived.share_address}
                </code>
                <button
                  type="button"
                  onClick={() => void copyText(derived.share_address)}
                  className="inline-flex shrink-0 items-center gap-1 rounded border border-zinc-700 px-2 py-1 text-zinc-300 hover:bg-zinc-800"
                >
                  {copied ? (
                    <Check className="h-3 w-3 text-emerald-400" />
                  ) : (
                    <Copy className="h-3 w-3" />
                  )}
                  Copy
                </button>
              </div>
            </div>
            <div className="text-zinc-400">
              Taproot Bitcoin Address:{" "}
              <code className="text-zinc-300">{derived.bitcoin_address}</code>
            </div>
            <div className="text-zinc-400">
              Witness Program:{" "}
              <code className="break-all text-zinc-300">
                {derived.witness_program}
              </code>
            </div>
            {nodes.length > 0 && (
              <div className="flex flex-wrap items-center gap-2 pt-2 border-t border-zinc-800">
                <select
                  value={targetNodeId}
                  onChange={(event) => setTargetNodeId(event.target.value)}
                  className="rounded-md border border-zinc-700 bg-zinc-900 px-2.5 py-1.5 text-xs text-zinc-200"
                >
                  {nodes.map((node) => (
                    <option key={node.id} value={node.id}>
                      {node.filename}
                    </option>
                  ))}
                </select>
                <button
                  type="button"
                  disabled={busy}
                  onClick={() => void applyToNode(derived.share_address)}
                  className="rounded-md bg-emerald-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-emerald-500 disabled:opacity-50"
                >
                  Apply as miner_address
                </button>
              </div>
            )}
          </div>
        )}
      </div>

      <div className="rounded-xl border border-zinc-800 bg-zinc-900/40 p-5 space-y-4">
        <div className="flex items-center gap-2 text-sm font-semibold text-zinc-200">
          <KeyRound className="h-4 w-4 text-amber-400" />
          Encode External Taproot witness_program (64-char hex)
        </div>
        <div className="flex flex-col gap-3 md:flex-row">
          <input
            type="text"
            value={witnessHex}
            onChange={(event) => setWitnessHex(event.target.value)}
            placeholder="a3ea4c1c5f042ae7fbd086bc7f30e2a08c8b6753c4631db7d4b1fcb3ab941900"
            className="flex-1 rounded-lg border border-zinc-800 bg-zinc-950 px-3 py-2 font-mono text-xs text-zinc-100 focus:border-amber-500 focus:outline-none"
          />
          <button
            type="button"
            disabled={busy}
            onClick={() => void handleEncode()}
            className="rounded-lg border border-amber-500/40 bg-amber-500/15 px-4 py-2 text-xs font-semibold text-amber-300 hover:bg-amber-500/25 disabled:opacity-50"
          >
            Encode for {network}
          </button>
        </div>
        {encodedResult && (
          <div className="rounded-lg border border-zinc-800 bg-zinc-950 px-4 py-3 text-xs">
            <code className="break-all text-amber-300">{encodedResult}</code>
          </div>
        )}
      </div>
    </div>
  );
}
