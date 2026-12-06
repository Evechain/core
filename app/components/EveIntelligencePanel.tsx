"use client";

import { useMemo, useState } from "react";
import {
  AlertTriangle,
  ArrowRight,
  Compass,
  GitFork,
  Layers,
  Network,
  ShieldAlert,
  ShieldCheck,
} from "lucide-react";
import { shortenHash } from "@/lib/format";
import { VerificationTag, HashChip } from "./StatusBadge";
import type {
  CanonicalEventDto,
  ConnectedPeerDto,
  ConsensusSummaryDto,
  ContractDto,
  GhostAssessmentDto,
  LoanDto,
  LocalNodePeerDto,
  NodeDto,
  NodeStatusDto,
  ParticipantDto,
  RegionDto,
  SignerNodeDto,
  SnapshotDto,
  SpaceDto,
  TokenDto,
  WalletDto,
} from "@/lib/types";

export type ExplorerTabId =
  | "eve"
  | "overview"
  | "nodes"
  | "web4"
  | "regions"
  | "wallets"
  | "tokens"
  | "vectors"
  | "consensus"
  | "dag"
  | "sandbox"
  | "activity";

interface EveIntelligencePanelProps {
  status: NodeStatusDto;
  spaces: SpaceDto[];
  regions: RegionDto[];
  wallets: WalletDto[];
  tokens: TokenDto[];
  participants: ParticipantDto[];
  nodes: NodeDto[];
  peers: ConnectedPeerDto[];
  localNodePeer: LocalNodePeerDto | null;
  signers: SignerNodeDto[];
  consensusSummary: ConsensusSummaryDto | null;
  contracts: ContractDto[];
  loans: LoanDto[];
  ghostAssessment: GhostAssessmentDto | null;
  events: CanonicalEventDto[];
  snapshots: SnapshotDto[];
  onNavigate: (tab: ExplorerTabId, focusId?: string) => void;
}

interface GraphNodeItem {
  id: string;
  label: string;
  sublabel: string;
  kind: "local" | "peer" | "node" | "signer" | "network" | "space" | "region" | "wallet" | "token";
  x: number;
  y: number;
  healthy: boolean;
  tab: ExplorerTabId;
  meta: Record<string, string | number | boolean | null>;
}

interface GraphEdgeItem {
  from: string;
  to: string;
  label: string;
}

export function EveIntelligencePanel({
  status,
  spaces,
  regions,
  wallets,
  tokens,
  participants,
  nodes,
  peers,
  localNodePeer,
  signers,
  consensusSummary,
  contracts,
  loans,
  ghostAssessment,
  events,
  snapshots,
  onNavigate,
}: EveIntelligencePanelProps) {
  const [graphMode, setGraphMode] = useState<"topology" | "hierarchy">("topology");
  const [selectedNodeId, setSelectedNodeId] = useState<string | null>(null);

  const diagnostics = useMemo(() => {
    const items: Array<{
      severity: "critical" | "warning" | "ok";
      title: string;
      detail: string;
      tab: ExplorerTabId;
    }> = [];

    if (status.verification_status === "UNAVAILABLE") {
      items.push({
        severity: "critical",
        title: "Authoritative Rust Node Unreachable",
        detail: `No response from ${status.db_path}. All ledger roots, replay checks, and entity inventories are marked UNAVAILABLE without synthetic fallbacks.`,
        tab: "nodes",
      });
      return items;
    }

    if (status.equivocation_count > 0) {
      items.push({
        severity: "critical",
        title: `${status.equivocation_count} Consensus Equivocation(s) Recorded`,
        detail: "Double-signing evidence detected in the consensus store. Inspect conflicting proposal digests immediately.",
        tab: "consensus",
      });
    }

    if (status.verification_status === "INVALID" || status.replay_status === "INVALID") {
      items.push({
        severity: "critical",
        title: "Ledger Replay or Proof Integrity Failure",
        detail: "Deterministic event replay, certificate signatures, or storage consistency failed validation.",
        tab: "dag",
      });
    } else if (status.verification_status === "UNVERIFIED") {
      items.push({
        severity: "warning",
        title: "Partial Verification Coverage",
        detail: "Node is reachable, but at least one certificate, supply breakdown, or replay proof is unverified.",
        tab: "dag",
      });
    }

    if (ghostAssessment && ghostAssessment.total_ghost_entities > 0) {
      items.push({
        severity: "warning",
        title: `${ghostAssessment.total_ghost_entities} Ghost / Parentless Entity Detected`,
        detail: `Risk flags: ${ghostAssessment.risk_flags.join(", ") || "Parentless entities bound directly to network scope"}.`,
        tab: "regions",
      });
    }

    if (status.signer_count > 0 && consensusSummary) {
      const hasQuorum = consensusSummary.total_active_weight >= consensusSummary.required_weight;
      if (!hasQuorum) {
        items.push({
          severity: "critical",
          title: "Insufficient Active Signer Weight for BFT Quorum",
          detail: `Active weight ${consensusSummary.total_active_weight} is below required ${consensusSummary.required_weight}.`,
          tab: "consensus",
        });
      }
    }

    if (items.length === 0) {
      items.push({
        severity: "ok",
        title: "Protocol State, Replay & BFT Quorum Healthy",
        detail: `${status.event_count} canonical events replayed cleanly across ${snapshots.length} certified checkpoints with zero equivocations.`,
        tab: "overview",
      });
    }

    return items;
  }, [status, ghostAssessment, consensusSummary, snapshots.length]);

  const topologyGraph = useMemo(() => {
    const graphNodes: GraphNodeItem[] = [];
    const graphEdges: GraphEdgeItem[] = [];

    if (status.verification_status === "UNAVAILABLE") {
      return { nodes: graphNodes, edges: graphEdges };
    }

    const centerId = localNodePeer?.node_id || status.node_id || "local_node";
    graphNodes.push({
      id: centerId,
      label: shortenHash(centerId, 10, 4),
      sublabel: `${localNodePeer?.node_kind ?? "LOCAL NODE"} · h=${status.height ?? status.state_root.logical_clock}`,
      kind: "local",
      x: 420,
      y: 170,
      healthy: status.db_integrity_ok,
      tab: "nodes",
      meta: {
        node_id: centerId,
        peer_id: localNodePeer?.peer_id ?? status.peer_id ?? "—",
        height: status.height ?? status.state_root.logical_clock,
        storage_engine: status.storage_engine,
        protocol_version: status.protocol_version ?? "unknown",
      },
    });

    const nodeIds = new Set<string>([centerId]);

    // Connected P2P peers on left arc
    const visiblePeers = peers.slice(0, 6);
    visiblePeers.forEach((p, idx) => {
      const id = `peer:${p.peer_id}`;
      const angle = Math.PI * 0.72 + (idx - (visiblePeers.length - 1) / 2) * 0.36;
      const x = 420 + Math.cos(angle) * 235;
      const y = 170 + Math.sin(angle) * 120;
      graphNodes.push({
        id,
        label: p.node_id ? shortenHash(p.node_id, 10, 4) : shortenHash(p.peer_id, 8, 6),
        sublabel: `P2P Peer · h=${p.sync_height}`,
        kind: "peer",
        x,
        y,
        healthy: p.connected,
        tab: "nodes",
        meta: {
          peer_id: p.peer_id,
          node_id: p.node_id ?? "unidentified",
          connected: p.connected,
          sync_height: p.sync_height,
          addresses: p.addresses.join(", ") || "none",
        },
      });
      graphEdges.push({ from: centerId, to: id, label: p.connected ? "libp2p" : "seen" });
    });

    // Registered nodes (excluding local) on top/bottom
    const regOthers = nodes.filter((n) => n.node_id !== centerId).slice(0, 6);
    regOthers.forEach((n, idx) => {
      if (nodeIds.has(n.node_id)) return;
      nodeIds.add(n.node_id);
      const x = 220 + idx * 115;
      const y = idx % 2 === 0 ? 48 : 292;
      graphNodes.push({
        id: n.node_id,
        label: shortenHash(n.node_id, 10, 4),
        sublabel: `${n.node_kind ?? "NODE"} · h=${n.sync_height ?? 0}`,
        kind: "node",
        x: Math.min(720, x),
        y,
        healthy: n.active,
        tab: "nodes",
        meta: {
          node_id: n.node_id,
          node_kind: n.node_kind ?? "Unknown",
          sync_height: n.sync_height ?? 0,
          signer_eligible: n.signer_eligible ?? false,
          listen_addr: n.listen_addr || "—",
        },
      });
      graphEdges.push({ from: centerId, to: n.node_id, label: "registry" });
    });

    // Active consensus signers on right arc
    const visibleSigners = signers.slice(0, 6);
    visibleSigners.forEach((s, idx) => {
      const id = `signer:${s.node_id}`;
      const angle = -Math.PI * 0.28 + (idx - (visibleSigners.length - 1) / 2) * 0.36;
      const x = 420 + Math.cos(angle) * 245;
      const y = 170 + Math.sin(angle) * 120;
      graphNodes.push({
        id,
        label: shortenHash(s.label || s.node_id, 12, 4),
        sublabel: `Signer · w=${s.weight}`,
        kind: "signer",
        x,
        y,
        healthy: s.active,
        tab: "consensus",
        meta: {
          signer_id: s.node_id,
          weight: s.weight,
          active: s.active,
          public_key_hex: s.public_key_hex,
        },
      });
      graphEdges.push({ from: centerId, to: id, label: "bft" });
    });

    return { nodes: graphNodes, edges: graphEdges };
  }, [status, localNodePeer, peers, nodes, signers]);

  const hierarchyGraph = useMemo(() => {
    const graphNodes: GraphNodeItem[] = [];
    const graphEdges: GraphEdgeItem[] = [];

    if (status.verification_status === "UNAVAILABLE") {
      return { nodes: graphNodes, edges: graphEdges };
    }

    const netId = `net:${status.network_name}`;
    graphNodes.push({
      id: netId,
      label: status.network_name,
      sublabel: `${status.network_mode} · ${spaces.length} spaces`,
      kind: "network",
      x: 420,
      y: 42,
      healthy: status.verification_status !== "INVALID",
      tab: "overview",
      meta: {
        network_id: status.network_name,
        profile: status.network_mode,
        spaces: spaces.length,
        regions: regions.length,
      },
    });

    const visSpaces = spaces.slice(0, 4);
    visSpaces.forEach((s, idx) => {
      const x = 150 + idx * 180;
      graphNodes.push({
        id: s.space_id,
        label: s.name || shortenHash(s.space_id, 8, 4),
        sublabel: `Space${s.ghost ? " · Ghost" : ""}`,
        kind: "space",
        x,
        y: 125,
        healthy: !s.ghost,
        tab: "regions",
        meta: {
          space_id: s.space_id,
          visibility: s.visibility,
          ghost: s.ghost,
          owner_pubkey: s.owner_pubkey,
        },
      });
      graphEdges.push({ from: netId, to: s.space_id, label: "space" });
    });

    const visRegions = regions.slice(0, 5);
    visRegions.forEach((r, idx) => {
      const x = 100 + idx * 160;
      graphNodes.push({
        id: r.region_id,
        label: r.region_prefix ? `${r.region_name} (${r.region_prefix})` : r.region_name,
        sublabel: `Region${r.ghost ? " · Ghost" : ""}`,
        kind: "region",
        x,
        y: 215,
        healthy: !r.ghost,
        tab: "regions",
        meta: {
          region_id: r.region_id,
          space_id: r.space_id ?? "none",
          ghost: Boolean(r.ghost),
          auth_ratio_bps: r.auth_ratio_bps,
        },
      });
      const parentSpace = r.space_id && visSpaces.some((s) => s.space_id === r.space_id)
        ? r.space_id
        : netId;
      graphEdges.push({ from: parentSpace, to: r.region_id, label: r.ghost ? "ghost" : "region" });
    });

    const visWallets = wallets.slice(0, 4);
    visWallets.forEach((w, idx) => {
      const x = 110 + idx * 145;
      graphNodes.push({
        id: w.wallet_id,
        label: w.label || shortenHash(w.wallet_id, 8, 4),
        sublabel: `Wallet · ${w.balances.length} tok`,
        kind: "wallet",
        x,
        y: 300,
        healthy: !w.ghost,
        tab: "wallets",
        meta: {
          wallet_id: w.wallet_id,
          region_id: w.region_id ?? "none",
          receive_policy: w.receive_policy?.mode ?? "OPEN",
          auth_ratio: w.auth_ratio,
        },
      });
      const parentReg = w.region_id && visRegions.some((r) => r.region_id === w.region_id)
        ? w.region_id
        : netId;
      graphEdges.push({ from: parentReg, to: w.wallet_id, label: "wallet" });
    });

    const visTokens = tokens.slice(0, 2);
    visTokens.forEach((t, idx) => {
      const x = 670 + idx * 110;
      graphNodes.push({
        id: t.token_id,
        label: t.symbol || t.name,
        sublabel: `Token · ${t.conservation.verification_status}`,
        kind: "token",
        x,
        y: 300,
        healthy: t.conservation.verification_status !== "INVALID",
        tab: "tokens",
        meta: {
          token_id: t.token_id,
          total_supply: t.total_supply,
          conserved: t.conservation.conserved,
        },
      });
      const parentReg = visRegions.some((r) => r.region_id === t.region_id) ? t.region_id : netId;
      graphEdges.push({ from: parentReg, to: t.token_id, label: "token" });
    });

    return { nodes: graphNodes, edges: graphEdges };
  }, [status, spaces, regions, wallets, tokens]);

  const activeGraph = graphMode === "topology" ? topologyGraph : hierarchyGraph;
  const nodeLookup = new Map(activeGraph.nodes.map((n) => [n.id, n]));
  const selectedNode =
    (selectedNodeId && nodeLookup.get(selectedNodeId)) || activeGraph.nodes[0] || null;

  return (
    <div className="space-y-6">
      {/* Eve Header Banner */}
      <section className="border border-slate-200 bg-white p-5">
        <div className="flex flex-wrap items-start justify-between gap-4">
          <div className="max-w-3xl">
            <div className="flex items-center gap-2 text-[11px] font-semibold uppercase tracking-[0.14em] text-blue-700">
              <Compass className="h-3.5 w-3.5" />
              <span>Eve · Unified Network Intelligence</span>
            </div>
            <h1 className="mt-1.5 text-xl font-semibold tracking-tight text-slate-950">
              Evechain Protocol Health, Topology &amp; Discovery
            </h1>
            <p className="mt-1 text-xs leading-relaxed text-slate-600">
              Live architectural intelligence synthesized directly from the authoritative Rust node runtime, consensus state, hierarchical ownership ledger, and cryptographic proof engine.
            </p>
          </div>
          <div className="flex flex-wrap items-center gap-2 border border-slate-200 bg-slate-50 px-3 py-2 text-xs">
            <span className="text-slate-500">Verification</span>
            <VerificationTag status={status.verification_status} />
            <span className="text-slate-300">|</span>
            <span className="text-slate-500">Replay</span>
            <VerificationTag status={status.replay_status} />
          </div>
        </div>

        {/* Protocol Compatibility Strip */}
        <div className="mt-4 grid grid-cols-2 gap-3 border-t border-slate-100 pt-4 text-xs sm:grid-cols-4 lg:grid-cols-6">
          <div>
            <div className="text-[10px] font-medium uppercase tracking-wider text-slate-400">Network ID</div>
            <div className="mt-0.5 truncate font-mono font-semibold text-slate-900">{status.network_name}</div>
          </div>
          <div>
            <div className="text-[10px] font-medium uppercase tracking-wider text-slate-400">Profile / Web4</div>
            <div className="mt-0.5 font-mono text-slate-800">
              {status.network_mode} · {status.web4_enabled === false ? "Web4 Off" : status.web4_enabled ? "Web4 On" : "Unknown"}
            </div>
          </div>
          <div>
            <div className="text-[10px] font-medium uppercase tracking-wider text-slate-400">Protocol</div>
            <div className="mt-0.5 truncate font-mono text-slate-800">{status.protocol_version ?? "unknown"}</div>
          </div>
          <div>
            <div className="text-[10px] font-medium uppercase tracking-wider text-slate-400">Height / Epoch</div>
            <div className="mt-0.5 font-mono tabular-nums text-slate-800">
              h={status.height ?? status.state_root.logical_clock} · ep={status.epoch ?? 0} · r={status.current_round ?? 0}
            </div>
          </div>
          <div>
            <div className="text-[10px] font-medium uppercase tracking-wider text-slate-400">P2P Peers / Nodes</div>
            <div className="mt-0.5 font-mono tabular-nums text-slate-800">
              {peers.length} peers · {nodes.length} reg
            </div>
          </div>
          <div>
            <div className="text-[10px] font-medium uppercase tracking-wider text-slate-400">Genesis Commitment</div>
            <div className="mt-0.5">
              <HashChip value={status.genesis_commitment} head={8} tail={6} />
            </div>
          </div>
        </div>
      </section>

      {/* Diagnostics & Advisories */}
      <section className="grid grid-cols-1 gap-3 md:grid-cols-2">
        {diagnostics.map((d, i) => (
          <div
            key={i}
            className={`flex items-start justify-between gap-4 border p-4 text-xs ${
              d.severity === "critical"
                ? "border-red-200 bg-red-50/70 text-red-950"
                : d.severity === "warning"
                  ? "border-amber-200 bg-amber-50/70 text-amber-950"
                  : "border-emerald-200 bg-emerald-50/70 text-emerald-950"
            }`}
          >
            <div className="flex items-start gap-2.5">
              {d.severity === "critical" ? (
                <ShieldAlert className="mt-0.5 h-4 w-4 shrink-0 text-red-600" />
              ) : d.severity === "warning" ? (
                <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0 text-amber-600" />
              ) : (
                <ShieldCheck className="mt-0.5 h-4 w-4 shrink-0 text-emerald-600" />
              )}
              <div>
                <div className="font-semibold">{d.title}</div>
                <p className="mt-0.5 opacity-90">{d.detail}</p>
              </div>
            </div>
            <button
              type="button"
              onClick={() => onNavigate(d.tab)}
              className="inline-flex shrink-0 items-center gap-1 border border-current/20 bg-white/80 px-2.5 py-1 text-[11px] font-medium hover:bg-white"
            >
              <span>Inspect</span>
              <ArrowRight className="h-3 w-3" />
            </button>
          </div>
        ))}
      </section>

      {/* Interactive Topology & Relationship Graph */}
      <div className="grid grid-cols-1 gap-6 xl:grid-cols-3">
        <section className="border border-slate-200 bg-white xl:col-span-2">
          <div className="flex flex-wrap items-center justify-between gap-3 border-b border-slate-200 px-5 py-3.5">
            <div>
              <h2 className="text-sm font-semibold text-slate-900">
                {graphMode === "topology"
                  ? "Live Node, P2P Peer & Signer Topology"
                  : "Hierarchical Ownership & Ghost Scope Map"}
              </h2>
              <p className="text-xs text-slate-500">
                Rendered strictly from reported node, peer, signer, and hierarchy records (no synthetic coordinates)
              </p>
            </div>
            <div className="flex border border-slate-200 bg-slate-50 p-0.5 text-xs">
              <button
                type="button"
                onClick={() => {
                  setGraphMode("topology");
                  setSelectedNodeId(null);
                }}
                className={`px-2.5 py-1 font-medium ${
                  graphMode === "topology"
                    ? "bg-white text-slate-900 shadow-2xs"
                    : "text-slate-600 hover:text-slate-900"
                }`}
              >
                Node &amp; Signer Topology
              </button>
              <button
                type="button"
                onClick={() => {
                  setGraphMode("hierarchy");
                  setSelectedNodeId(null);
                }}
                className={`px-2.5 py-1 font-medium ${
                  graphMode === "hierarchy"
                    ? "bg-white text-slate-900 shadow-2xs"
                    : "text-slate-600 hover:text-slate-900"
                }`}
              >
                Space → Wallet Hierarchy
              </button>
            </div>
          </div>

          {activeGraph.nodes.length === 0 ? (
            <div className="flex h-80 flex-col items-center justify-center p-6 text-center text-xs text-slate-500">
              <Network className="mb-2 h-6 w-6 text-slate-400" />
              <div className="font-semibold text-slate-700">Topology Unavailable</div>
              <p className="mt-1 max-w-md">
                Connect an Evechain Rust node via EVECHAIN_API_URL to render real P2P peers, consensus signers, and hierarchical entity ownership edges.
              </p>
            </div>
          ) : (
            <div className="overflow-x-auto bg-slate-50/40 p-3">
              <svg
                viewBox="0 0 840 340"
                className="h-72 w-full min-w-[600px]"
                role="img"
                aria-label="Eve network topology graph"
              >
                {activeGraph.edges.map((edge, idx) => {
                  const a = nodeLookup.get(edge.from);
                  const b = nodeLookup.get(edge.to);
                  if (!a || !b) return null;
                  const mx = (a.x + b.x) / 2;
                  const my = (a.y + b.y) / 2;
                  return (
                    <g key={`${edge.from}-${edge.to}-${idx}`}>
                      <line
                        x1={a.x}
                        y1={a.y}
                        x2={b.x}
                        y2={b.y}
                        stroke={edge.label === "ghost" ? "#a855f7" : "#cbd5e1"}
                        strokeWidth={1.5}
                        strokeDasharray={edge.label === "ghost" ? "4 3" : undefined}
                      />
                      <text
                        x={mx}
                        y={my - 4}
                        textAnchor="middle"
                        className="fill-slate-400 font-mono text-[9px]"
                      >
                        {edge.label}
                      </text>
                    </g>
                  );
                })}
                {activeGraph.nodes.map((node) => {
                  const isSelected = selectedNode?.id === node.id;
                  const fill =
                    node.kind === "local" || node.kind === "network"
                      ? "#0f172a"
                      : node.kind === "signer"
                        ? "#ecfdf5"
                        : node.kind === "peer"
                          ? "#eff6ff"
                          : "#ffffff";
                  const textFill =
                    node.kind === "local" || node.kind === "network" ? "#ffffff" : "#0f172a";
                  const stroke = isSelected
                    ? "#2563eb"
                    : !node.healthy
                      ? "#f59e0b"
                      : "#cbd5e1";
                  return (
                    <g
                      key={node.id}
                      onClick={() => setSelectedNodeId(node.id)}
                      className="cursor-pointer"
                    >
                      <rect
                        x={node.x - 64}
                        y={node.y - 22}
                        width={128}
                        height={44}
                        rx={2}
                        fill={fill}
                        stroke={stroke}
                        strokeWidth={isSelected ? 2 : 1}
                      />
                      <text
                        x={node.x}
                        y={node.y - 3}
                        textAnchor="middle"
                        fill={textFill}
                        className="font-mono text-[10px] font-semibold"
                      >
                        {node.label}
                      </text>
                      <text
                        x={node.x}
                        y={node.y + 12}
                        textAnchor="middle"
                        fill={node.kind === "local" || node.kind === "network" ? "#94a3b8" : "#64748b"}
                        className="font-mono text-[9px]"
                      >
                        {node.sublabel}
                      </text>
                    </g>
                  );
                })}
              </svg>
            </div>
          )}
        </section>

        {/* Contextual Node / Object Inspector */}
        <section className="border border-slate-200 bg-white">
          <div className="border-b border-slate-200 px-5 py-3.5">
            <h2 className="text-sm font-semibold text-slate-900">Relationship Inspector</h2>
            <p className="text-xs text-slate-500">Click any graph node to trace bindings</p>
          </div>
          {selectedNode ? (
            <div className="space-y-4 p-5 text-xs">
              <div>
                <div className="font-mono text-[10px] uppercase tracking-wider text-slate-400">
                  {selectedNode.kind}
                </div>
                <div className="mt-0.5 font-mono text-sm font-semibold text-slate-900">
                  {selectedNode.label}
                </div>
                <div className="text-slate-500">{selectedNode.sublabel}</div>
              </div>

              <div className="divide-y divide-slate-100 border border-slate-200">
                {Object.entries(selectedNode.meta).map(([k, v]) => (
                  <div key={k} className="flex items-center justify-between gap-2 px-3 py-2">
                    <span className="font-mono text-[11px] text-slate-500">{k}</span>
                    <span className="max-w-[180px] truncate font-mono text-[11px] text-slate-900" title={String(v ?? "")}>
                      {v === null || v === undefined ? "—" : String(v)}
                    </span>
                  </div>
                ))}
              </div>

              <button
                type="button"
                onClick={() => onNavigate(selectedNode.tab, selectedNode.id)}
                className="inline-flex w-full items-center justify-center gap-1.5 bg-slate-900 px-4 py-2 text-xs font-medium text-white hover:bg-slate-800"
              >
                <span>Open in {selectedNode.tab} explorer</span>
                <ArrowRight className="h-3.5 w-3.5" />
              </button>
            </div>
          ) : (
            <div className="p-5 text-xs text-slate-500">
              No node selected. When connected to a live node, Eve displays bindings between P2P peers, signers, and spaces.
            </div>
          )}
        </section>
      </div>

      {/* Protocol Discovery Matrix */}
      <section className="border border-slate-200 bg-white">
        <div className="border-b border-slate-200 px-5 py-3.5">
          <h2 className="text-sm font-semibold text-slate-900">
            Evechain Protocol Architecture Coverage
          </h2>
          <p className="text-xs text-slate-500">
            Every core subsystem implemented in Evechain Core with direct exploration links
          </p>
        </div>
        <div className="grid grid-cols-1 divide-y divide-slate-100 md:grid-cols-2 md:divide-x md:divide-y-0 lg:grid-cols-3">
          {[
            {
              title: "Web4 Principals & Capabilities",
              metric: status.web4_enabled ? "Active on genesis" : "Check summary",
              desc: "Distinguishes Persons, Entities, Agents, and Network Participants. Explicit DENY rules always override ALLOW; Agents require assignments + scoped grants.",
              tab: "web4" as ExplorerTabId,
              icon: ShieldCheck,
            },
            {
              title: "3D Vector Tokens & DeEco",
              metric: `${tokens.length} tokens · ${wallets.length} wallets`,
              desc: "Balances track 3D vectors [token, auth_ratio_au, energy]. Only token (dim 0) transfers across scopes; burn vs drain fees stay auditable.",
              tab: "tokens" as ExplorerTabId,
              icon: Layers,
            },
            {
              title: "BFT Quorum Consensus",
              metric: `${signers.length} signers · ${snapshots.length} certs`,
              desc: `Weighted supermajority (>=${consensusSummary?.quorum_threshold_bps ?? 6667} bps) produces Quorum Certificates with equivocation detection.`,
              tab: "consensus" as ExplorerTabId,
              icon: GitFork,
            },
            {
              title: "Spaces, Regions & Ghost Scope",
              metric: `${spaces.length} spaces · ${regions.length} regions`,
              desc: "Hierarchical custody with optional Ghost parentless binding under Network scope, tracked via GhostAssessment commitments.",
              tab: "regions" as ExplorerTabId,
              icon: Network,
            },
            {
              title: "Deterministic vContracts & vLoans",
              metric: `${contracts.length} contracts · ${loans.length} loans`,
              desc: "Deterministic state machines rejecting nondeterministic host I/O, plus collateralized loan escrow and interest accrual.",
              tab: "vectors" as ExplorerTabId,
              icon: Layers,
            },
            {
              title: "Event DAG & State Reconstruction",
              metric: `${events.length} events · ${participants.length} participants`,
              desc: "BLAKE3 parent-linked DAG, replay equivalence verification, and per-entity deterministic state reconstruction from genesis.",
              tab: "dag" as ExplorerTabId,
              icon: Compass,
            },
          ].map((card) => {
            const Icon = card.icon;
            return (
              <button
                key={card.title}
                type="button"
                onClick={() => onNavigate(card.tab)}
                className="flex flex-col justify-between border-b border-slate-100 p-5 text-left transition-colors hover:bg-slate-50"
              >
                <div>
                  <div className="flex items-center justify-between">
                    <span className="inline-flex items-center gap-1.5 text-xs font-semibold text-slate-900">
                      <Icon className="h-3.5 w-3.5 text-blue-600" />
                      {card.title}
                    </span>
                    <span className="font-mono text-[11px] text-slate-500">{card.metric}</span>
                  </div>
                  <p className="mt-2 text-xs leading-relaxed text-slate-600">{card.desc}</p>
                </div>
                <div className="mt-3 inline-flex items-center gap-1 font-mono text-[11px] font-medium text-blue-700">
                  <span>Explore</span>
                  <ArrowRight className="h-3 w-3" />
                </div>
              </button>
            );
          })}
        </div>
      </section>
    </div>
  );
}
