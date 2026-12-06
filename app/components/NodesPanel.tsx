"use client";

import { useState, type FormEvent } from "react";
import { Cpu, Link2, Server, Shield, Users } from "lucide-react";
import { formatTimestampMs, shortenHash } from "@/lib/format";
import { HashChip, VerificationTag } from "./StatusBadge";
import type {
  ConnectedPeerDto,
  LocalNodePeerDto,
  NodeDto,
  NodeStatusDto,
  ParticipantDto,
} from "@/lib/types";

interface NodesPanelProps {
  status: NodeStatusDto;
  nodes: NodeDto[];
  peers: ConnectedPeerDto[];
  localNodePeer: LocalNodePeerDto | null;
  participants: ParticipantDto[];
  adminToken: string;
  onAdminTokenChange: (t: string) => void;
  onRefresh: () => Promise<void>;
  onNotify: (kind: "success" | "error", msg: string) => void;
}

export function NodesPanel({
  status,
  nodes,
  peers,
  localNodePeer,
  participants,
  adminToken,
  onAdminTokenChange,
  onRefresh,
  onNotify,
}: NodesPanelProps) {
  const [selectedDetail, setSelectedDetail] = useState<{
    kind: "node" | "peer" | "participant";
    id: string;
    data: unknown;
  } | null>(null);
  const [multiaddr, setMultiaddr] = useState("");
  const [connecting, setConnecting] = useState(false);

  async function inspectNode(nodeId: string, fallback: unknown) {
    setSelectedDetail({ kind: "node", id: nodeId, data: fallback });
    try {
      const res = await fetch(`/api/nodes/${encodeURIComponent(nodeId)}`);
      if (res.ok) {
        const d = (await res.json()) as { node?: unknown };
        if (d.node) setSelectedDetail({ kind: "node", id: nodeId, data: d.node });
      }
    } catch {
      // Keep snapshot fallback
    }
  }

  async function inspectParticipant(participantId: string, fallback: unknown) {
    setSelectedDetail({ kind: "participant", id: participantId, data: fallback });
    try {
      const res = await fetch(`/api/participants/${encodeURIComponent(participantId)}`);
      if (res.ok) {
        const d = (await res.json()) as unknown;
        setSelectedDetail({ kind: "participant", id: participantId, data: d });
      }
    } catch {
      // Keep snapshot fallback
    }
  }

  async function handleConnectPeer(e: FormEvent) {
    e.preventDefault();
    if (!multiaddr.trim()) return;
    setConnecting(true);
    try {
      const headers: Record<string, string> = { "Content-Type": "application/json" };
      if (adminToken.trim()) headers["X-Admin-Token"] = adminToken.trim();
      const res = await fetch("/api/nodes/connect", {
        method: "POST",
        headers,
        body: JSON.stringify({ multiaddr: multiaddr.trim() }),
      });
      const data = (await res.json()) as { error?: string };
      if (!res.ok) {
        onNotify("error", data.error ?? "Peer connection rejected");
        return;
      }
      setMultiaddr("");
      await onRefresh();
      onNotify("success", "P2P peer dial submitted to local node");
    } catch (err) {
      onNotify("error", err instanceof Error ? err.message : "Peer connection failed");
    } finally {
      setConnecting(false);
    }
  }

  return (
    <div className="space-y-6">
      {/* Local Node Runtime Summary */}
      <section className="border border-slate-200 bg-white">
        <div className="flex flex-wrap items-center justify-between gap-3 border-b border-slate-200 px-5 py-3.5">
          <div className="flex items-center gap-2">
            <Server className="h-4 w-4 text-blue-600" />
            <div>
              <h2 className="text-sm font-semibold text-slate-900">Local Node Runtime</h2>
              <p className="text-xs text-slate-500">
                Authoritative endpoint {status.db_path} · {status.storage_engine}
              </p>
            </div>
          </div>
          <VerificationTag status={status.verification_status} />
        </div>
        <div className="grid grid-cols-1 divide-y divide-slate-100 text-xs sm:grid-cols-2 sm:divide-x sm:divide-y-0 lg:grid-cols-4">
          <div className="p-4">
            <div className="text-[10px] font-medium uppercase tracking-wider text-slate-400">Node ID</div>
            <div className="mt-1">
              <HashChip value={localNodePeer?.node_id || status.node_id} head={12} tail={6} />
            </div>
            <div className="mt-1 font-mono text-[11px] text-slate-500">
              {localNodePeer?.node_kind ?? status.network_mode}
            </div>
          </div>
          <div className="p-4">
            <div className="text-[10px] font-medium uppercase tracking-wider text-slate-400">libp2p Peer ID</div>
            <div className="mt-1">
              <HashChip value={localNodePeer?.peer_id || status.peer_id} head={10} tail={8} />
            </div>
            <div className="mt-1 font-mono text-[11px] text-slate-500">
              Discovery: {status.discovery_mode ?? "unknown"}
            </div>
          </div>
          <div className="p-4">
            <div className="text-[10px] font-medium uppercase tracking-wider text-slate-400">Listen Addresses</div>
            <div className="mt-1 space-y-0.5 font-mono text-[11px] text-slate-800">
              {localNodePeer?.listen_addresses?.length ? (
                localNodePeer.listen_addresses.map((addr) => (
                  <div key={addr} className="truncate" title={addr}>{addr}</div>
                ))
              ) : (
                <span className="text-slate-400">None reported</span>
              )}
            </div>
          </div>
          <div className="p-4">
            <div className="text-[10px] font-medium uppercase tracking-wider text-slate-400">Key Custody &amp; Sync</div>
            <div className="mt-1 font-mono text-xs font-semibold text-slate-900">
              h={localNodePeer?.height ?? status.height ?? status.state_root.logical_clock}
            </div>
            <div className="mt-1 font-mono text-[11px] text-slate-500">
              keys: {status.key_storage_mode ?? "unknown"}
            </div>
          </div>
        </div>
      </section>

      <div className="grid grid-cols-1 gap-6 xl:grid-cols-3">
        <div className="space-y-6 xl:col-span-2">
          {/* Registered Nodes */}
          <section className="border border-slate-200 bg-white">
            <div className="flex items-center justify-between border-b border-slate-200 px-5 py-3.5">
              <div className="flex items-center gap-2">
                <Cpu className="h-4 w-4 text-slate-700" />
                <h2 className="text-sm font-semibold text-slate-900">
                  Registered Network Nodes ({nodes.length})
                </h2>
              </div>
              <span className="font-mono text-[11px] text-slate-500">Click row for live node status</span>
            </div>
            <div className="overflow-x-auto">
              <table className="w-full border-collapse text-left text-xs">
                <thead>
                  <tr className="border-b border-slate-200 bg-slate-50 text-[11px] font-medium uppercase tracking-wider text-slate-500">
                    <th className="px-5 py-2.5">Node ID</th>
                    <th className="px-4 py-2.5">Kind &amp; Version</th>
                    <th className="px-4 py-2.5">Advertised Address</th>
                    <th className="px-4 py-2.5 text-right">Sync Height</th>
                    <th className="px-5 py-2.5 text-right">Health</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-slate-100">
                  {nodes.length === 0 ? (
                    <tr>
                      <td colSpan={5} className="px-5 py-6 text-center text-slate-500">
                        No registered node records reported by the backend.
                      </td>
                    </tr>
                  ) : (
                    nodes.map((n) => (
                      <tr
                        key={n.node_id}
                        onClick={() => void inspectNode(n.node_id, n)}
                        className="cursor-pointer hover:bg-slate-50"
                      >
                        <td className="px-5 py-3">
                          <div className="font-mono font-semibold text-slate-900">{shortenHash(n.node_id, 12, 6)}</div>
                          <div className="font-mono text-[11px] text-slate-400">
                            {n.participant_id ? shortenHash(n.participant_id, 10, 4) : "no participant"}
                          </div>
                        </td>
                        <td className="px-4 py-3 font-mono text-slate-700">
                          <div>{n.node_kind ?? (n.roles[0] || "NODE")}</div>
                          <div className="text-[11px] text-slate-400">{n.protocol_version ?? "—"}</div>
                        </td>
                        <td className="px-4 py-3 font-mono text-[11px] text-slate-600">
                          {n.advertised_addresses?.[0] || n.listen_addr || "—"}
                        </td>
                        <td className="px-4 py-3 text-right font-mono tabular-nums text-slate-800">
                          {n.sync_height ?? 0}
                        </td>
                        <td className="px-5 py-3 text-right">
                          <VerificationTag status={n.active ? "ACTIVE" : "OFFLINE"} />
                        </td>
                      </tr>
                    ))
                  )}
                </tbody>
              </table>
            </div>
          </section>

          {/* Connected P2P Peers */}
          <section className="border border-slate-200 bg-white">
            <div className="border-b border-slate-200 px-5 py-3.5">
              <h2 className="text-sm font-semibold text-slate-900">
                Connected P2P Peers ({peers.length})
              </h2>
            </div>
            <div className="overflow-x-auto">
              <table className="w-full border-collapse text-left text-xs">
                <thead>
                  <tr className="border-b border-slate-200 bg-slate-50 text-[11px] font-medium uppercase tracking-wider text-slate-500">
                    <th className="px-5 py-2.5">Peer ID</th>
                    <th className="px-4 py-2.5">Bound Node ID</th>
                    <th className="px-4 py-2.5">Agent Version</th>
                    <th className="px-4 py-2.5 text-right">Sync Height</th>
                    <th className="px-5 py-2.5 text-right">State</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-slate-100">
                  {peers.length === 0 ? (
                    <tr>
                      <td colSpan={5} className="px-5 py-6 text-center text-slate-500">
                        No P2P peers connected or reported.
                      </td>
                    </tr>
                  ) : (
                    peers.map((p) => (
                      <tr
                        key={p.peer_id}
                        onClick={() => setSelectedDetail({ kind: "peer", id: p.peer_id, data: p })}
                        className="cursor-pointer hover:bg-slate-50"
                      >
                        <td className="px-5 py-3 font-mono text-slate-900">{shortenHash(p.peer_id, 12, 8)}</td>
                        <td className="px-4 py-3 font-mono text-slate-600">{p.node_id ?? "unverified"}</td>
                        <td className="px-4 py-3 font-mono text-[11px] text-slate-500">{p.agent_version || "—"}</td>
                        <td className="px-4 py-3 text-right font-mono tabular-nums text-slate-800">{p.sync_height}</td>
                        <td className="px-5 py-3 text-right">
                          <VerificationTag status={p.connected ? "ACTIVE" : "OFFLINE"} />
                        </td>
                      </tr>
                    ))
                  )}
                </tbody>
              </table>
            </div>
          </section>

          {/* Network Participants & Scopes */}
          <section className="border border-slate-200 bg-white">
            <div className="flex items-center justify-between border-b border-slate-200 px-5 py-3.5">
              <div className="flex items-center gap-2">
                <Users className="h-4 w-4 text-slate-700" />
                <h2 className="text-sm font-semibold text-slate-900">
                  Network Participants &amp; Scope Grants ({participants.length})
                </h2>
              </div>
            </div>
            <div className="overflow-x-auto">
              <table className="w-full border-collapse text-left text-xs">
                <thead>
                  <tr className="border-b border-slate-200 bg-slate-50 text-[11px] font-medium uppercase tracking-wider text-slate-500">
                    <th className="px-5 py-2.5">Participant</th>
                    <th className="px-4 py-2.5">Identity Pubkey</th>
                    <th className="px-4 py-2.5">Scope Grants</th>
                    <th className="px-4 py-2.5">Status</th>
                    <th className="px-5 py-2.5 text-right">Joined</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-slate-100">
                  {participants.length === 0 ? (
                    <tr>
                      <td colSpan={5} className="px-5 py-6 text-center text-slate-500">
                        No participants registered on the current ledger.
                      </td>
                    </tr>
                  ) : (
                    participants.map((p) => (
                      <tr
                        key={p.participant_id}
                        onClick={() => void inspectParticipant(p.participant_id, p)}
                        className="cursor-pointer hover:bg-slate-50"
                      >
                        <td className="px-5 py-3">
                          <div className="font-semibold text-slate-900">{p.display_name}</div>
                          <div className="font-mono text-[11px] text-slate-400">{p.participant_id}</div>
                        </td>
                        <td className="px-4 py-3 font-mono text-slate-600">
                          {shortenHash(p.identity_pubkey, 10, 6)}
                        </td>
                        <td className="px-4 py-3 font-mono text-[11px] text-slate-700">
                          {p.scopes.length > 0
                            ? p.scopes.map((s) => s.level).join(", ")
                            : "None"}
                          {p.signer_eligible ? " · signer_eligible" : ""}
                        </td>
                        <td className="px-4 py-3">
                          <VerificationTag status={p.status ?? (p.active ? "ACTIVE" : "REVOKED")} />
                        </td>
                        <td className="px-5 py-3 text-right font-mono tabular-nums text-slate-500">
                          {formatTimestampMs(p.created_at_ms)}
                        </td>
                      </tr>
                    ))
                  )}
                </tbody>
              </table>
            </div>
          </section>
        </div>

        {/* Right Column: Detail Drawer + Admin Peer Connect */}
        <div className="space-y-6">
          <section className="border border-slate-200 bg-white">
            <div className="border-b border-slate-200 px-5 py-3.5">
              <h2 className="text-sm font-semibold text-slate-900">Node / Peer / Participant Detail</h2>
              <p className="text-xs text-slate-500">Select a row on the left to inspect</p>
            </div>
            {selectedDetail ? (
              <div className="p-5">
                <div className="mb-3 flex items-center justify-between text-xs">
                  <span className="font-mono uppercase text-slate-400">{selectedDetail.kind}</span>
                  <HashChip value={selectedDetail.id} head={12} tail={6} />
                </div>
                <pre className="max-h-96 overflow-auto bg-slate-950 p-3.5 font-mono text-[11px] leading-relaxed text-emerald-100">
                  {JSON.stringify(selectedDetail.data, null, 2)}
                </pre>
              </div>
            ) : (
              <div className="p-5 text-xs text-slate-500">
                Click any registered node, connected P2P peer, or participant record to load full cryptographic identity and scope details.
              </div>
            )}
          </section>

          <section className="border border-slate-200 bg-white">
            <div className="flex items-center gap-2 border-b border-slate-200 px-5 py-3.5">
              <Shield className="h-4 w-4 text-amber-600" />
              <div>
                <h2 className="text-sm font-semibold text-slate-900">Operator Peer Dial (Admin)</h2>
                <p className="text-xs text-slate-500">Requires server-configured admin token</p>
              </div>
            </div>
            <form onSubmit={handleConnectPeer} className="space-y-3 p-5 text-xs">
              <div>
                <label className="mb-1 block font-medium text-slate-700">Peer Multiaddr</label>
                <input
                  type="text"
                  required
                  value={multiaddr}
                  onChange={(e) => setMultiaddr(e.target.value)}
                  placeholder="/ip4/127.0.0.1/tcp/9000/p2p/12D3KooW..."
                  className="w-full border border-slate-300 px-2.5 py-2 font-mono text-xs focus:border-blue-600 focus:outline-none"
                />
              </div>
              <div>
                <label className="mb-1 block font-medium text-slate-700">Admin Token (X-Admin-Token)</label>
                <input
                  type="password"
                  value={adminToken}
                  onChange={(e) => onAdminTokenChange(e.target.value)}
                  placeholder="Required for /api/nodes/connect"
                  className="w-full border border-slate-300 px-2.5 py-2 font-mono text-xs focus:border-blue-600 focus:outline-none"
                />
              </div>
              <button
                type="submit"
                disabled={connecting}
                className="inline-flex w-full items-center justify-center gap-1.5 bg-slate-900 px-4 py-2 text-xs font-medium text-white hover:bg-slate-800 disabled:opacity-50"
              >
                <Link2 className="h-3.5 w-3.5" />
                {connecting ? "Dialing Peer..." : "Connect P2P Peer"}
              </button>
            </form>
          </section>
        </div>
      </div>
    </div>
  );
}
