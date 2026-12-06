"use client";

import { useCallback, useEffect, useState } from "react";
import {
  Activity,
  Coins,
  Compass,
  Cpu,
  GitBranch,
  Globe,
  KeyRound,
  Menu,
  Network,
  Radio,
  RefreshCw,
  Scale,
  Search,
  Server,
  ShieldCheck,
  Terminal,
  Wallet,
  X,
} from "lucide-react";
import type { WorkbenchInitialProps } from "@/lib/server/snapshot-mapper";
import type {
  BrowserSignerKey,
  CanonicalEventDto,
  ConnectedPeerDto,
  ConsensusSummaryDto,
  ContractDto,
  DrainRewardDto,
  EquivocationEvidenceDto,
  GhostAssessmentDto,
  HierarchyCommitmentsDto,
  LoanDto,
  LocalNodePeerDto,
  NodeDto,
  NodeStatusDto,
  ParticipantDto,
  ProgramDto,
  RegionDto,
  ReplayDto,
  SignerNodeDto,
  SnapshotDto,
  SpaceDto,
  TokenDto,
  VectorRecordDto,
  VectorStateDto,
  WalletDto,
} from "@/lib/types";
import { ActivityPanel } from "./ActivityPanel";
import { ConsensusPanel } from "./ConsensusPanel";
import { DagInspectorPanel } from "./DagInspectorPanel";
import { EveIntelligencePanel, type ExplorerTabId } from "./EveIntelligencePanel";
import { GlobalSearchModal } from "./GlobalSearchModal";
import { NodesPanel } from "./NodesPanel";
import { OverviewPanel } from "./OverviewPanel";
import { RegionsPanel } from "./RegionsPanel";
import { SandboxPanel } from "./SandboxPanel";
import { VerificationTag } from "./StatusBadge";
import { TokensPanel } from "./TokensPanel";
import { VectorsPanel } from "./VectorsPanel";
import { WalletsPanel } from "./WalletsPanel";
import { Web4Panel } from "./Web4Panel";

interface NavItem {
  id: ExplorerTabId;
  label: string;
  group: "Intelligence" | "Infrastructure" | "Economy" | "Ledger";
  icon: typeof Activity;
}

const NAV_ITEMS: NavItem[] = [
  { id: "eve", label: "Eve Intelligence", group: "Intelligence", icon: Compass },
  { id: "overview", label: "Network Overview", group: "Intelligence", icon: Activity },
  { id: "nodes", label: "Nodes & Peers", group: "Infrastructure", icon: Server },
  { id: "consensus", label: "BFT Consensus", group: "Infrastructure", icon: Scale },
  { id: "web4", label: "Web4 Principals", group: "Infrastructure", icon: ShieldCheck },
  { id: "regions", label: "Spaces & Regions", group: "Economy", icon: Globe },
  { id: "wallets", label: "Wallets & Signers", group: "Economy", icon: Wallet },
  { id: "tokens", label: "Tokens & DeEco", group: "Economy", icon: Coins },
  { id: "vectors", label: "Contracts & Loans", group: "Economy", icon: Network },
  { id: "dag", label: "Event DAG & Proofs", group: "Ledger", icon: GitBranch },
  { id: "sandbox", label: "Vector Language (.vx)", group: "Ledger", icon: Terminal },
  { id: "activity", label: "Activity Feed", group: "Ledger", icon: Radio },
];

const NAV_GROUPS: Array<NavItem["group"]> = [
  "Intelligence",
  "Infrastructure",
  "Economy",
  "Ledger",
];

const VALID_TABS = new Set<ExplorerTabId>(NAV_ITEMS.map((item) => item.id));

export interface AtlasWorkbenchProps extends WorkbenchInitialProps {
  initialTab?: string;
  initialFocusId?: string;
}

export function AtlasWorkbench({
  initialStatus,
  initialSpaces,
  initialRegions,
  initialWallets,
  initialTokens,
  initialVectors,
  initialRewards,
  initialSigners,
  initialParticipants,
  initialNodes,
  initialPeers = [],
  localNodePeer: initialLocalNodePeer = null,
  consensusSummary: initialConsensusSummary = null,
  equivocations: initialEquivocations = [],
  initialContracts,
  initialLoans,
  initialPrograms,
  ghostAssessment: initialGhostAssessment,
  hierarchyCommitments: initialHierarchyCommitments,
  initialEvents,
  initialRecords,
  initialSnapshots,
  drainPolicy,
  initialTab,
  initialFocusId,
}: AtlasWorkbenchProps) {
  const resolvedInitialTab: ExplorerTabId =
    initialTab && VALID_TABS.has(initialTab as ExplorerTabId)
      ? (initialTab as ExplorerTabId)
      : "eve";

  const [activeTab, setActiveTab] = useState<ExplorerTabId>(resolvedInitialTab);
  const [focusId, setFocusId] = useState<string | null>(initialFocusId ?? null);
  const [sidebarOpen, setSidebarOpen] = useState(false);
  const [searchOpen, setSearchOpen] = useState(false);

  const [status, setStatus] = useState<NodeStatusDto>(initialStatus);
  const [spaces, setSpaces] = useState<SpaceDto[]>(initialSpaces);
  const [regions, setRegions] = useState<RegionDto[]>(initialRegions);
  const [wallets, setWallets] = useState<WalletDto[]>(initialWallets);
  const [tokens, setTokens] = useState<TokenDto[]>(initialTokens);
  const [vectors, setVectors] = useState<VectorStateDto[]>(initialVectors);
  const [rewards, setRewards] = useState<DrainRewardDto[]>(initialRewards);
  const [signers, setSigners] = useState<SignerNodeDto[]>(initialSigners);
  const [participants, setParticipants] = useState<ParticipantDto[]>(initialParticipants);
  const [nodes, setNodes] = useState<NodeDto[]>(initialNodes);
  const [peers, setPeers] = useState<ConnectedPeerDto[]>(initialPeers);
  const [localNodePeer, setLocalNodePeer] = useState<LocalNodePeerDto | null>(initialLocalNodePeer);
  const [consensusSummary, setConsensusSummary] = useState<ConsensusSummaryDto | null>(
    initialConsensusSummary,
  );
  const [equivocations, setEquivocations] = useState<EquivocationEvidenceDto[]>(
    initialEquivocations,
  );
  const [contracts, setContracts] = useState<ContractDto[]>(initialContracts);
  const [loans, setLoans] = useState<LoanDto[]>(initialLoans);
  const [programs, setPrograms] = useState<ProgramDto[]>(initialPrograms);
  const [ghostAssessment, setGhostAssessment] = useState<GhostAssessmentDto | null>(
    initialGhostAssessment,
  );
  const [hierarchyCommitments, setHierarchyCommitments] =
    useState<HierarchyCommitmentsDto | null>(initialHierarchyCommitments);
  const [events, setEvents] = useState<CanonicalEventDto[]>(initialEvents);
  const [records, setRecords] = useState<VectorRecordDto[]>(initialRecords);
  const [snapshots, setSnapshots] = useState<SnapshotDto[]>(initialSnapshots);

  // Ephemeral in-memory secrets only
  const [signerKeys, setSignerKeys] = useState<Record<string, BrowserSignerKey>>({});
  const [activeSignerId, setActiveSignerId] = useState<string | null>(null);
  const [adminToken, setAdminToken] = useState("");

  const [refreshing, setRefreshing] = useState(false);
  const [toast, setToast] = useState<{ kind: "success" | "error"; message: string } | null>(null);

  const navigateTo = useCallback((tab: ExplorerTabId, nextFocusId?: string) => {
    setActiveTab(tab);
    setFocusId(nextFocusId ?? null);
    setSidebarOpen(false);
    if (typeof window !== "undefined") {
      const url = new URL(window.location.href);
      url.searchParams.set("tab", tab);
      if (nextFocusId) {
        url.searchParams.set("id", nextFocusId);
      } else {
        url.searchParams.delete("id");
      }
      window.history.replaceState({}, "", url.toString());
    }
  }, []);

  useEffect(() => {
    function handleKeyDown(e: KeyboardEvent) {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        setSearchOpen((prev) => !prev);
      }
    }
    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, []);

  const notify = useCallback((kind: "success" | "error", message: string) => {
    setToast({ kind, message });
    setTimeout(() => {
      setToast((prev) => (prev?.message === message ? null : prev));
    }, 5000);
  }, []);

  const refreshAll = useCallback(async () => {
    setRefreshing(true);
    try {
      const [explorerRes, vectorsRes, recordsRes] = await Promise.all([
        fetch("/api/explorer", { cache: "no-store" }),
        fetch("/api/vectors", { cache: "no-store" }),
        fetch("/api/records", { cache: "no-store" }),
      ]);

      if (explorerRes.ok) {
        const d = (await explorerRes.json()) as { mapped?: WorkbenchInitialProps };
        if (d.mapped) {
          setStatus(d.mapped.initialStatus);
          setSpaces(d.mapped.initialSpaces);
          setRegions(d.mapped.initialRegions);
          setWallets(d.mapped.initialWallets);
          setTokens(d.mapped.initialTokens);
          setSigners(d.mapped.initialSigners);
          setParticipants(d.mapped.initialParticipants);
          setNodes(d.mapped.initialNodes);
          setPeers(d.mapped.initialPeers ?? []);
          setLocalNodePeer(d.mapped.localNodePeer ?? null);
          setConsensusSummary(d.mapped.consensusSummary ?? null);
          setEquivocations(d.mapped.equivocations ?? []);
          setContracts(d.mapped.initialContracts);
          setLoans(d.mapped.initialLoans);
          setPrograms(d.mapped.initialPrograms);
          setGhostAssessment(d.mapped.ghostAssessment);
          setHierarchyCommitments(d.mapped.hierarchyCommitments);
          setEvents(d.mapped.initialEvents);
          setSnapshots(d.mapped.initialSnapshots);
        }
      }
      if (vectorsRes.ok) {
        const d = (await vectorsRes.json()) as {
          vectors?: VectorStateDto[];
          rewards?: DrainRewardDto[];
        };
        if (d.vectors) setVectors(d.vectors);
        if (d.rewards) setRewards(d.rewards);
      }
      if (recordsRes.ok) {
        const d = (await recordsRes.json()) as { records?: VectorRecordDto[] };
        if (d.records) setRecords(d.records);
      }
    } catch (err) {
      notify("error", err instanceof Error ? err.message : "Failed to refresh node state");
    } finally {
      setRefreshing(false);
    }
  }, [notify]);

  async function handleRunReplay(): Promise<ReplayDto | null> {
    const res = await fetch("/api/replay");
    const data = (await res.json()) as ReplayDto & { error?: string };
    if (!res.ok) {
      notify("error", data.error ?? "Replay verification failed");
      return null;
    }
    await refreshAll();
    notify(
      data.matches_stored_state ? "success" : "error",
      data.matches_stored_state
        ? `Replay verified (${data.events_replayed ?? data.applied_event_hashes.length} canonical events)`
        : `Replay mismatch: ${data.mismatch_reasons.join("; ")}`,
    );
    return data;
  }

  async function handleCreateSnapshot() {
    const res = await fetch("/api/snapshot", { cache: "no-store" });
    const data = (await res.json()) as { snapshots?: SnapshotDto[]; error?: string };
    if (!res.ok) {
      notify("error", data.error ?? "Certificate inspection failed");
      return;
    }
    if (data.snapshots) setSnapshots(data.snapshots);
    await refreshAll();
    const count = data.snapshots?.length ?? 0;
    notify("success", `Verified ${count} consensus checkpoint(s) against live state`);
  }

  async function handleCreateBackup(filename?: string, explicitAdminToken?: string) {
    const tokenToSend = (explicitAdminToken ?? adminToken).trim();
    const headers: Record<string, string> = { "Content-Type": "application/json" };
    if (tokenToSend) {
      headers["X-Admin-Token"] = tokenToSend;
    }
    const res = await fetch("/api/backup", {
      method: "POST",
      headers,
      body: JSON.stringify(filename ? { filename } : {}),
    });
    const data = (await res.json()) as { backup_path?: string; error?: string };
    if (!res.ok) {
      notify("error", data.error ?? "Backup failed");
      return;
    }
    notify("success", `Storage backup prepared at ${data.backup_path}`);
  }

  const activeSigner = activeSignerId ? signerKeys[activeSignerId] : null;
  const activeNav = NAV_ITEMS.find((i) => i.id === activeTab) ?? NAV_ITEMS[0];

  function renderNavGroups(closeDrawer?: boolean) {
    return (
      <div className="space-y-4 p-3">
        {NAV_GROUPS.map((groupName) => (
          <div key={groupName}>
            <div className="mb-1 px-3 font-mono text-[10px] font-semibold uppercase tracking-[0.12em] text-slate-400">
              {groupName}
            </div>
            <div className="space-y-0.5">
              {NAV_ITEMS.filter((i) => i.group === groupName).map((item) => {
                const Icon = item.icon;
                const active = activeTab === item.id;
                return (
                  <button
                    key={item.id}
                    type="button"
                    onClick={() => {
                      navigateTo(item.id);
                      if (closeDrawer) setSidebarOpen(false);
                    }}
                    className={`flex w-full items-center gap-2.5 px-3 py-2 text-left text-xs font-medium transition-colors ${
                      active
                        ? "bg-slate-900 text-white"
                        : "text-slate-600 hover:bg-slate-100 hover:text-slate-900"
                    }`}
                  >
                    <Icon className="h-3.5 w-3.5 shrink-0" />
                    <span>{item.label}</span>
                  </button>
                );
              })}
            </div>
          </div>
        ))}
      </div>
    );
  }

  return (
    <div className="flex min-h-screen bg-slate-50 text-slate-900">
      {/* Desktop Sidebar */}
      <aside className="hidden w-64 shrink-0 flex-col justify-between border-r border-slate-200 bg-white lg:flex">
        <div>
          <div className="border-b border-slate-200 px-5 py-4">
            <div className="flex items-center gap-2">
              <Cpu className="h-4 w-4 text-blue-600" />
              <span className="text-xs font-bold tracking-wide text-slate-950">
                EVECHAIN EXPLORER
              </span>
            </div>
            <div className="mt-1 font-mono text-[11px] text-slate-500">
              Eve · Web4 Network Intelligence
            </div>
          </div>

          <nav aria-label="Primary Navigation">{renderNavGroups(false)}</nav>
        </div>

        <div className="border-t border-slate-200 p-4">
          <div className="mb-1 text-[10px] font-medium uppercase text-slate-400">Active Signer</div>
          <div className="truncate font-mono text-xs font-semibold text-slate-800">
            {activeSigner ? activeSigner.label : "None Selected"}
          </div>
          <button
            type="button"
            onClick={() => navigateTo("wallets")}
            className="mt-2.5 flex w-full items-center justify-center gap-1.5 border border-slate-300 bg-white px-3 py-1.5 text-xs font-medium text-slate-800 hover:bg-slate-50"
          >
            <KeyRound className="h-3.5 w-3.5 text-blue-600" />
            <span>Manage Keyrings</span>
          </button>
        </div>
      </aside>

      {/* Mobile Sidebar Drawer */}
      {sidebarOpen && (
        <div className="fixed inset-0 z-40 flex lg:hidden">
          <div
            className="fixed inset-0 bg-slate-900/40"
            onClick={() => setSidebarOpen(false)}
          />
          <aside className="relative z-50 flex w-64 flex-col justify-between overflow-y-auto bg-white">
            <div>
              <div className="flex items-center justify-between border-b border-slate-200 px-4 py-3.5">
                <span className="text-xs font-bold tracking-wide text-slate-950">
                  EVECHAIN EXPLORER
                </span>
                <button
                  type="button"
                  onClick={() => setSidebarOpen(false)}
                  className="p-1 text-slate-500"
                >
                  <X className="h-4 w-4" />
                </button>
              </div>
              <nav>{renderNavGroups(true)}</nav>
            </div>
            <div className="border-t border-slate-200 p-4">
              <button
                type="button"
                onClick={() => {
                  setSidebarOpen(false);
                  navigateTo("wallets");
                }}
                className="w-full border border-slate-300 bg-white px-3 py-2 text-xs font-medium text-slate-800"
              >
                {activeSigner ? `Signer: ${activeSigner.label}` : "Unlock Signer"}
              </button>
            </div>
          </aside>
        </div>
      )}

      {/* Main Content Shell */}
      <div className="flex min-w-0 flex-1 flex-col">
        <header className="sticky top-0 z-20 flex h-14 items-center justify-between gap-4 border-b border-slate-200 bg-white px-4 sm:px-6">
          <div className="flex min-w-0 items-center gap-3">
            <button
              type="button"
              onClick={() => setSidebarOpen(true)}
              className="p-1.5 text-slate-600 hover:bg-slate-100 lg:hidden"
              aria-label="Open navigation"
            >
              <Menu className="h-4 w-4" />
            </button>
            <div className="truncate text-xs">
              <span className="font-semibold text-slate-400">EVE</span>
              <span className="mx-2 text-slate-300">/</span>
              <span className="font-semibold text-slate-950">{activeNav.label}</span>
            </div>
          </div>

          <div className="hidden items-center gap-3 font-mono text-[11px] text-slate-500 xl:flex">
            <span>{status.network_name}</span>
            <span>·</span>
            <span>{status.event_count} events</span>
            <span>·</span>
            <VerificationTag status={status.verification_status} />
          </div>

          <div className="flex shrink-0 items-center gap-2">
            <button
              type="button"
              onClick={() => setSearchOpen(true)}
              className="inline-flex items-center gap-2 border border-slate-200 bg-slate-50 px-3 py-1.5 text-xs text-slate-600 transition-colors hover:bg-slate-100 hover:text-slate-900"
            >
              <Search className="h-3.5 w-3.5" />
              <span className="hidden sm:inline">Search network...</span>
              <kbd className="hidden border border-slate-200 bg-white px-1 font-mono text-[10px] text-slate-400 sm:inline">
                ⌘K
              </kbd>
            </button>
            <button
              type="button"
              onClick={() => void refreshAll()}
              disabled={refreshing}
              className="inline-flex items-center gap-1.5 whitespace-nowrap border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 transition-colors hover:bg-slate-50 disabled:opacity-50"
            >
              <RefreshCw className={`h-3.5 w-3.5 ${refreshing ? "animate-spin" : ""}`} />
              <span className="hidden sm:inline">Refresh</span>
            </button>
            <button
              type="button"
              onClick={() => navigateTo("wallets")}
              className={`inline-flex items-center gap-1.5 whitespace-nowrap px-3 py-1.5 text-xs font-medium transition-colors ${
                activeSigner
                  ? "border border-emerald-200 bg-emerald-50 text-emerald-800 hover:bg-emerald-100"
                  : "bg-blue-600 text-white hover:bg-blue-700"
              }`}
            >
              <KeyRound className="h-3.5 w-3.5" />
              <span>{activeSigner ? activeSigner.label : "Unlock Signer"}</span>
            </button>
          </div>
        </header>

        {toast && (
          <div
            className={`border-b px-6 py-2.5 text-xs font-medium ${
              toast.kind === "success"
                ? "border-emerald-200 bg-emerald-50 text-emerald-900"
                : "border-red-200 bg-red-50 text-red-900"
            }`}
          >
            {toast.message}
          </div>
        )}

        <main className="mx-auto w-full max-w-7xl flex-1 p-4 sm:p-6">
          {activeTab === "eve" && (
            <EveIntelligencePanel
              status={status}
              spaces={spaces}
              regions={regions}
              wallets={wallets}
              tokens={tokens}
              participants={participants}
              nodes={nodes}
              peers={peers}
              localNodePeer={localNodePeer}
              signers={signers}
              consensusSummary={consensusSummary}
              contracts={contracts}
              loans={loans}
              ghostAssessment={ghostAssessment}
              events={events}
              snapshots={snapshots}
              onNavigate={navigateTo}
            />
          )}
          {activeTab === "overview" && (
            <OverviewPanel
              status={status}
              spaces={spaces}
              regions={regions}
              wallets={wallets}
              tokens={tokens}
              participants={participants}
              nodes={nodes}
              peers={peers}
              consensusSummary={consensusSummary}
              contracts={contracts}
              loans={loans}
              ghostAssessment={ghostAssessment}
              hierarchyCommitments={hierarchyCommitments}
              events={events}
              snapshots={snapshots}
              hasSession={true}
              onRunReplay={handleRunReplay}
              onCreateSnapshot={handleCreateSnapshot}
              onCreateBackup={() => handleCreateBackup()}
              onNavigate={navigateTo}
              onOpenAuth={() => navigateTo("wallets")}
            />
          )}
          {activeTab === "nodes" && (
            <NodesPanel
              status={status}
              nodes={nodes}
              peers={peers}
              localNodePeer={localNodePeer}
              participants={participants}
              adminToken={adminToken}
              onAdminTokenChange={setAdminToken}
              onRefresh={refreshAll}
              onNotify={notify}
            />
          )}
          {activeTab === "consensus" && (
            <ConsensusPanel
              status={status}
              consensusSummary={consensusSummary}
              signers={signers}
              certificates={snapshots}
              equivocations={equivocations}
            />
          )}
          {activeTab === "regions" && (
            <RegionsPanel
              networkId={status.network_name}
              spaces={spaces}
              regions={regions}
              hierarchyCommitments={hierarchyCommitments}
              focusId={focusId}
              signerKeys={signerKeys}
              activeSignerId={activeSignerId}
              onOpenWallets={() => navigateTo("wallets")}
              onRefresh={refreshAll}
              onNotify={notify}
            />
          )}
          {activeTab === "wallets" && (
            <WalletsPanel
              networkId={status.network_name}
              wallets={wallets}
              regions={regions}
              focusId={focusId}
              signerKeys={signerKeys}
              activeSignerId={activeSignerId}
              onSelectSigner={(id) => {
                setActiveSignerId(id);
                notify("success", "Active signer updated for signed ledger transactions.");
              }}
              onAddSigner={(key) => {
                setSignerKeys((prev) => ({ ...prev, [key.wallet_id]: key }));
                setActiveSignerId(key.wallet_id);
              }}
              onRefresh={refreshAll}
              onNotify={notify}
            />
          )}
          {activeTab === "tokens" && (
            <TokensPanel
              networkId={status.network_name}
              tokens={tokens}
              wallets={wallets}
              rewards={rewards}
              drainPolicy={drainPolicy}
              focusId={focusId}
              signerKeys={signerKeys}
              activeSignerId={activeSignerId}
              onOpenWallets={() => navigateTo("wallets")}
              onRefresh={refreshAll}
              onNotify={notify}
            />
          )}
          {activeTab === "vectors" && (
            <VectorsPanel
              networkId={status.network_name}
              regions={regions}
              wallets={wallets}
              tokens={tokens}
              contracts={contracts}
              loans={loans}
              initialVectors={vectors}
              focusId={focusId}
              signerKeys={signerKeys}
              activeSignerId={activeSignerId}
              onOpenWallets={() => navigateTo("wallets")}
              onRefresh={refreshAll}
              onNotify={notify}
            />
          )}
          {activeTab === "dag" && (
            <DagInspectorPanel
              events={events}
              records={records}
              snapshots={snapshots}
              focusId={focusId}
              hasSession={true}
              adminToken={adminToken}
              onAdminTokenChange={setAdminToken}
              onOpenAuth={() => navigateTo("wallets")}
              onCreateSnapshot={handleCreateSnapshot}
              onCreateBackup={handleCreateBackup}
            />
          )}
          {activeTab === "sandbox" && (
            <SandboxPanel
              networkId={status.network_name}
              programs={programs}
              focusId={focusId}
              signerKeys={signerKeys}
              activeSignerId={activeSignerId}
              onOpenWallets={() => navigateTo("wallets")}
              onRefresh={refreshAll}
              onNotify={notify}
            />
          )}
          {activeTab === "web4" && (
            <Web4Panel
              networkId={status.network_name}
              signerKeys={signerKeys}
              activeSignerId={activeSignerId}
              focusId={focusId}
              onOpenWallets={() => navigateTo("wallets")}
              onRefresh={refreshAll}
              onNotify={notify}
            />
          )}
          {activeTab === "activity" && (
            <ActivityPanel events={events} onRefresh={refreshAll} />
          )}
        </main>
      </div>

      <GlobalSearchModal
        open={searchOpen}
        onClose={() => setSearchOpen(false)}
        onSelectHit={(tab, id) => {
          navigateTo(tab, id);
          setSearchOpen(false);
        }}
      />
    </div>
  );
}
