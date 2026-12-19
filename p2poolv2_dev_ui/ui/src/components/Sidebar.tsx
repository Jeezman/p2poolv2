import {
  Activity,
  Bitcoin,
  Cpu,
  FlaskConical,
  KeyRound,
  Server,
} from "lucide-react";

export type NavTab =
  | "overview"
  | "nodes"
  | "bitcoin"
  | "miner"
  | "simulator"
  | "address";

interface SidebarProps {
  activeTab: NavTab;
  onSelectTab: (tab: NavTab) => void;
  runningNodeCount: number;
  totalNodeCount: number;
}

const NAV_ITEMS: { id: NavTab; label: string; icon: typeof Activity }[] = [
  { id: "overview", label: "Cluster Overview", icon: Activity },
  { id: "nodes", label: "Nodes & Configs", icon: Server },
  { id: "bitcoin", label: "Bitcoin Core", icon: Bitcoin },
  { id: "miner", label: "CPU Miner", icon: Cpu },
  { id: "simulator", label: "No-PoW Simulator", icon: FlaskConical },
  { id: "address", label: "Address Helper", icon: KeyRound },
];

export function Sidebar({
  activeTab,
  onSelectTab,
  runningNodeCount,
  totalNodeCount,
}: SidebarProps) {
  return (
    <aside className="flex w-64 shrink-0 flex-col border-r border-zinc-800 bg-zinc-950/90">
      <div className="border-b border-zinc-800 px-5 py-5">
        <div className="flex items-center gap-2.5">
          <div className="flex h-8 w-8 items-center justify-center rounded-lg bg-amber-500/15 text-amber-400 font-bold text-sm border border-amber-500/30">
            P2
          </div>
          <div>
            <h1 className="text-sm font-semibold tracking-tight text-zinc-100">
              P2Poolv2 Dev UI
            </h1>
            <p className="text-[11px] text-zinc-500">
              Local Node Orchestrator
            </p>
          </div>
        </div>
      </div>

      <nav className="flex-1 space-y-1 p-3">
        {NAV_ITEMS.map((item) => {
          const Icon = item.icon;
          const isActive = activeTab === item.id;
          return (
            <button
              key={item.id}
              type="button"
              onClick={() => onSelectTab(item.id)}
              className={`flex w-full items-center justify-between rounded-lg px-3 py-2.5 text-sm font-medium transition ${
                isActive
                  ? "bg-amber-500/15 text-amber-300 border border-amber-500/25"
                  : "text-zinc-400 hover:bg-zinc-900 hover:text-zinc-200 border border-transparent"
              }`}
            >
              <span className="flex items-center gap-2.5">
                <Icon className="h-4 w-4" />
                {item.label}
              </span>
              {item.id === "nodes" && (
                <span className="rounded-full bg-zinc-900 px-2 py-0.5 text-[11px] text-zinc-400">
                  {runningNodeCount}/{totalNodeCount}
                </span>
              )}
            </button>
          );
        })}
      </nav>

      <div className="border-t border-zinc-800 px-5 py-3 text-[11px] text-zinc-500">
        Bound to <code className="text-zinc-400">127.0.0.1</code> only
      </div>
    </aside>
  );
}
