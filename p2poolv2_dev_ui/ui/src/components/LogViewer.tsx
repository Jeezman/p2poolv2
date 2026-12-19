import { useEffect, useRef, useState } from "react";
import { Terminal, Trash2 } from "lucide-react";
import { LogLine, websocketUrl } from "../api/client";

interface LogViewerProps {
  wsPath: string;
  title: string;
  heightClass?: string;
}

export function LogViewer({
  wsPath,
  title,
  heightClass = "h-80",
}: LogViewerProps) {
  const [lines, setLines] = useState<LogLine[]>([]);
  const [connected, setConnected] = useState(false);
  const [autoScroll, setAutoScroll] = useState(true);
  const scrollContainerRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    setLines([]);
    const socket = new WebSocket(websocketUrl(wsPath));

    socket.onopen = () => setConnected(true);
    socket.onclose = () => setConnected(false);
    socket.onerror = () => setConnected(false);
    socket.onmessage = (event) => {
      try {
        const entry = JSON.parse(event.data) as LogLine;
        setLines((previous) => {
          const next = [...previous, entry];
          return next.length > 600 ? next.slice(next.length - 600) : next;
        });
      } catch {
        // Ignore malformed lines
      }
    };

    return () => {
      socket.close();
    };
  }, [wsPath]);

  useEffect(() => {
    const container = scrollContainerRef.current;
    if (autoScroll && container) {
      container.scrollTop = container.scrollHeight;
    }
  }, [lines, autoScroll]);

  return (
    <div className="rounded-xl border border-zinc-800 bg-zinc-950 overflow-hidden">
      <div className="flex items-center justify-between border-b border-zinc-800 bg-zinc-900/70 px-4 py-2.5">
        <div className="flex items-center gap-2 text-xs font-medium text-zinc-300">
          <Terminal className="h-3.5 w-3.5 text-amber-400" />
          <span>{title}</span>
          <span
            className={`ml-1 inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[11px] ${
              connected
                ? "bg-emerald-500/15 text-emerald-300"
                : "bg-zinc-800 text-zinc-400"
            }`}
          >
            <span
              className={`h-1.5 w-1.5 rounded-full ${
                connected ? "bg-emerald-400" : "bg-zinc-500"
              }`}
            />
            {connected ? "Live" : "Disconnected"}
          </span>
        </div>
        <div className="flex items-center gap-3 text-xs text-zinc-400">
          <label className="flex cursor-pointer items-center gap-1.5 select-none">
            <input
              type="checkbox"
              checked={autoScroll}
              onChange={(event) => setAutoScroll(event.target.checked)}
              className="accent-amber-500"
            />
            Auto-scroll
          </label>
          <button
            type="button"
            onClick={() => setLines([])}
            className="inline-flex items-center gap-1 rounded-md border border-zinc-700 px-2 py-1 text-xs text-zinc-300 hover:bg-zinc-800"
          >
            <Trash2 className="h-3 w-3" />
            Clear
          </button>
        </div>
      </div>

      <div
        ref={scrollContainerRef}
        className={`${heightClass} overflow-y-auto p-3 font-mono text-xs leading-5 text-zinc-300`}
      >
        {lines.length === 0 ? (
          <div className="text-zinc-500">Waiting for log output...</div>
        ) : (
          lines.map((entry, index) => (
            <div
              key={`${entry.timestamp_ms}-${index}`}
              className="whitespace-pre-wrap break-all hover:bg-zinc-900/60 px-1 rounded"
            >
              <span className="text-zinc-500 mr-2">
                {new Date(entry.timestamp_ms).toLocaleTimeString()}
              </span>
              <span
                className={
                  entry.stream === "stderr"
                    ? "text-amber-300"
                    : "text-zinc-200"
                }
              >
                {entry.line}
              </span>
            </div>
          ))
        )}
      </div>
    </div>
  );
}
