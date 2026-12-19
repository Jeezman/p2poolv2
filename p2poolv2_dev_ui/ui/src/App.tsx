import { useEffect, useRef, useState } from "react";
import { api, NodeListEntry } from "./api/client";
import { NavTab, Sidebar } from "./components/Sidebar";
import { AddressPage } from "./pages/AddressPage";
import { BitcoinPage } from "./pages/BitcoinPage";
import { MinerPage } from "./pages/MinerPage";
import { NodesPage } from "./pages/NodesPage";
import { OverviewPage } from "./pages/OverviewPage";
import { SimulatorPage } from "./pages/SimulatorPage";

export function App() {
  const [activeTab, setActiveTab] = useState<NavTab>("overview");
  const [nodes, setNodes] = useState<NodeListEntry[]>([]);
  const mainRef = useRef<HTMLElement | null>(null);

  useEffect(() => {
    const load = () => {
      void api
        .listNodes()
        .then((res) => setNodes(res.nodes))
        .catch(() => {});
    };
    load();
    const timer = window.setInterval(load, 5000);
    return () => window.clearInterval(timer);
  }, []);

  useEffect(() => {
    if (mainRef.current) {
      mainRef.current.scrollTop = 0;
    }
  }, [activeTab]);

  const runningCount = nodes.filter((node) => node.status.running).length;

  return (
    <div className="flex h-screen overflow-hidden bg-zinc-950 text-zinc-100">
      <Sidebar
        activeTab={activeTab}
        onSelectTab={setActiveTab}
        runningNodeCount={runningCount}
        totalNodeCount={nodes.length}
      />
      <main
        ref={mainRef}
        className="flex-1 overflow-y-auto px-8 py-7 [scrollbar-gutter:stable]"
      >
        <div className="mx-auto max-w-6xl">
          {activeTab === "overview" && (
            <OverviewPage onNavigateNodes={() => setActiveTab("nodes")} />
          )}
          {activeTab === "nodes" && <NodesPage />}
          {activeTab === "bitcoin" && <BitcoinPage />}
          {activeTab === "miner" && <MinerPage />}
          {activeTab === "simulator" && <SimulatorPage />}
          {activeTab === "address" && <AddressPage />}
        </div>
      </main>
    </div>
  );
}
