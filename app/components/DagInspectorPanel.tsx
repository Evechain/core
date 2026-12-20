"use client";

import { useEffect, useMemo, useState, type FormEvent } from "react";
import { Database, GitCommitHorizontal, RefreshCw, Search, ShieldCheck } from "lucide-react";
import {
  extractOperationLabel,
  formatTimestampMs,
  shortenHash,
} from "@/lib/format";
import { HashChip, VerificationTag } from "./StatusBadge";
import type {
  CanonicalEventDto,
  ReconstructionReportDto,
  SnapshotDto,
  VectorRecordDto,
} from "@/lib/types";

interface DagInspectorPanelProps {
  events: CanonicalEventDto[];
  records: VectorRecordDto[];
  snapshots: SnapshotDto[];
  focusId?: string | null;
  hasSession: boolean;
  adminToken: string;
  onAdminTokenChange: (token: string) => void;
  onOpenAuth: () => void;
  onCreateSnapshot: () => Promise<void>;
  onCreateBackup: (filename?: string, adminToken?: string) => Promise<void>;
}

const TX_LIFECYCLE_STAGES = [
  "SUBMITTED",
  "PENDING",
  "VALIDATED",
  "COMMITTED",
  "FINALIZED",
] as const;

export function DagInspectorPanel({
  events,
  records,
  snapshots,
  focusId,
  hasSession,
  adminToken,
  onAdminTokenChange,
  onOpenAuth,
  onCreateSnapshot,
  onCreateBackup,
}: DagInspectorPanelProps) {
  const [filterQuery, setFilterQuery] = useState("");
  const [lookupId, setLookupId] = useState("");
  const [lookupResult, setLookupResult] = useState<{
    record: VectorRecordDto | null;
    event: CanonicalEventDto | null;
    statusLabel?: string;
    receipt?: Record<string, unknown> | null;
  } | null>(null);
  const [lookupError, setLookupError] = useState<string | null>(null);

  const [extraEvents, setExtraEvents] = useState<CanonicalEventDto[]>([]);
  const [eventsOffset, setEventsOffset] = useState(0);
  const [loadingMoreEvents, setLoadingMoreEvents] = useState(false);

  const [selectedPayload, setSelectedPayload] = useState<unknown>(
    events[events.length - 1] ?? records[records.length - 1] ?? null,
  );
  const [selectedTitle, setSelectedTitle] = useState<string>(
    events.length > 0 ? "Latest Canonical Event" : "Inspection Output",
  );
  const [backupFilename, setBackupFilename] = useState("");
  const [busyAction, setBusyAction] = useState<string | null>(null);

  // Entity State Reconstruction state
  const [reconKind, setReconKind] = useState("wallet");
  const [reconId, setReconId] = useState("");
  const [reconLoading, setReconLoading] = useState(false);
  const [reconError, setReconError] = useState<string | null>(null);
  const [reconReport, setReconReport] = useState<ReconstructionReportDto | null>(null);

  const combinedEvents = useMemo(() => {
    const map = new Map<string, CanonicalEventDto>();
    for (const ev of extraEvents) map.set(ev.event_hash, ev);
    for (const ev of events) map.set(ev.event_hash, ev);
    return Array.from(map.values()).sort((a, b) => a.logical_clock - b.logical_clock);
  }, [events, extraEvents]);

  useEffect(() => {
    if (!focusId) return;
    const ev = combinedEvents.find(
      (e) => e.event_hash === focusId || e.event_id === focusId,
    );
    if (ev) {
      setSelectedTitle(`Event #${ev.logical_clock} · ${extractOperationLabel(ev.operation)}`);
      setSelectedPayload(ev);
      return;
    }
    const snap = snapshots.find((s) => s.snapshot_id === focusId);
    if (snap) {
      setSelectedTitle(`Certificate ${shortenHash(snap.snapshot_id, 10, 6)}`);
      setSelectedPayload(snap);
      return;
    }
    if (focusId.startsWith("tx_") || focusId.startsWith("evt_") || focusId.length === 64) {
      setLookupId(focusId);
    }
  }, [focusId, combinedEvents, snapshots]);

  const orderedEvents = useMemo(() => [...combinedEvents].reverse(), [combinedEvents]);
  const filteredEvents = useMemo(() => {
    const q = filterQuery.trim().toLowerCase();
    if (!q) return orderedEvents;
    return orderedEvents.filter(
      (ev) =>
        ev.event_hash.toLowerCase().includes(q) ||
        ev.event_id.toLowerCase().includes(q) ||
        ev.entity_id.toLowerCase().includes(q) ||
        extractOperationLabel(ev.operation).toLowerCase().includes(q),
    );
  }, [orderedEvents, filterQuery]);

  const orderedRecords = [...records].reverse();
  const filteredRecords = orderedRecords.filter((rec) => {
    const q = filterQuery.trim().toLowerCase();
    if (!q) return true;
    const reqId = String((rec.parameters as Record<string, unknown> | undefined)?.request_id ?? "");
    return (
      rec.recordId.toLowerCase().includes(q) ||
      rec.vectorId.toLowerCase().includes(q) ||
      rec.operation.toLowerCase().includes(q) ||
      reqId.toLowerCase().includes(q)
    );
  });

  // Visual DAG layout for the latest 14 events
  const dagLayout = useMemo(() => {
    const slice = combinedEvents.slice(-14);
    const byHash = new Map<string, { ev: CanonicalEventDto; x: number; y: number }>();
    slice.forEach((ev, idx) => {
      const col = idx % 7;
      const row = Math.floor(idx / 7);
      byHash.set(ev.event_hash, {
        ev,
        x: 68 + col * 112,
        y: 54 + row * 96,
      });
    });
    const edges: Array<{ x1: number; y1: number; x2: number; y2: number; key: string }> = [];
    for (const node of byHash.values()) {
      for (const pHash of node.ev.parent_hashes ?? []) {
        const parent = byHash.get(pHash);
        if (parent) {
          edges.push({
            x1: parent.x,
            y1: parent.y,
            x2: node.x,
            y2: node.y,
            key: `${parent.ev.event_hash}-${node.ev.event_hash}`,
          });
        }
      }
    }
    return { nodes: Array.from(byHash.values()), edges };
  }, [combinedEvents]);

  async function loadPage(nextOffset: number) {
    setLoadingMoreEvents(true);
    try {
      const res = await fetch(`/api/events?limit=50&offset=${nextOffset}`, { cache: "no-store" });
      if (res.ok) {
        const data = (await res.json()) as { events?: CanonicalEventDto[] };
        if (Array.isArray(data.events) && data.events.length > 0) {
          setExtraEvents((prev) => [...prev, ...data.events!]);
          setEventsOffset(nextOffset + data.events.length);
        }
      }
    } finally {
      setLoadingMoreEvents(false);
    }
  }

  async function handleLookup(e: FormEvent) {
    e.preventDefault();
    const id = lookupId.trim();
    if (!id) return;
    setLookupError(null);
    try {
      const res = await fetch(`/api/transactions/${encodeURIComponent(id)}`);
      const data = (await res.json()) as {
        record?: VectorRecordDto | null;
        event?: CanonicalEventDto | null;
        status?: string;
        receipt?: Record<string, unknown> | null;
        error?: string;
      };
      if (!res.ok) {
        setLookupError(data.error ?? "Transaction / event not found");
        setLookupResult(null);
        return;
      }
      const result = {
        record: data.record ?? null,
        event: data.event ?? null,
        statusLabel:
          data.status ??
          (data.event?.certified ? "FINALIZED" : data.event ? "COMMITTED" : undefined),
        receipt: data.receipt ?? null,
      };
      setLookupResult(result);
      setSelectedTitle(`Transaction Lookup: ${shortenHash(id, 12, 8)}`);
      setSelectedPayload(data);
    } catch (err) {
      setLookupError(err instanceof Error ? err.message : "Lookup failed");
    }
  }

  async function handleReconstruct(e: FormEvent) {
    e.preventDefault();
    if (!reconId.trim()) return;
    setReconLoading(true);
    setReconError(null);
    setReconReport(null);
    try {
      const res = await fetch("/api/reconstruction", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ entity_kind: reconKind, entity_id: reconId.trim() }),
      });
      const data = (await res.json()) as ReconstructionReportDto & { error?: string };
      if (!res.ok) {
        setReconError(data.error ?? "Reconstruction unavailable");
        return;
      }
      setReconReport(data);
      setSelectedTitle(`Reconstructed ${data.entity_kind}: ${data.entity_id}`);
      setSelectedPayload(data);
    } catch (err) {
      setReconError(err instanceof Error ? err.message : "Reconstruction failed");
    } finally {
      setReconLoading(false);
    }
  }

  async function handleSnapshot() {
    if (!hasSession) {
      onOpenAuth();
      return;
    }
    setBusyAction("snapshot");
    try {
      await onCreateSnapshot();
    } finally {
      setBusyAction(null);
    }
  }

  async function handleBackup(e: FormEvent) {
    e.preventDefault();
    if (!hasSession) {
      onOpenAuth();
      return;
    }
    setBusyAction("backup");
    try {
      await onCreateBackup(backupFilename || undefined, adminToken || undefined);
      setBackupFilename("");
    } finally {
      setBusyAction(null);
    }
  }

  return (
    <div className="space-y-6">
      {/* Lookup & Filter Strip */}
      <div className="grid grid-cols-1 gap-4 border border-slate-200 bg-white p-4 lg:grid-cols-2">
        <form onSubmit={handleLookup} className="flex items-center gap-2">
          <div className="relative flex-1">
            <Search className="pointer-events-none absolute left-2.5 top-2.5 h-3.5 w-3.5 text-slate-400" />
            <input
              type="text"
              value={lookupId}
              onChange={(e) => setLookupId(e.target.value)}
              placeholder="Inspect by tx_..., event_hash, event_id, or request_id..."
              className="w-full border border-slate-300 bg-white py-2 pl-8 pr-3 font-mono text-xs text-slate-900 focus:border-blue-600 focus:outline-none"
            />
          </div>
          <button
            type="submit"
            className="whitespace-nowrap bg-slate-900 px-3.5 py-2 text-xs font-medium text-white hover:bg-slate-800"
          >
            Inspect ID
          </button>
        </form>

        <div className="flex items-center gap-2">
          <input
            type="search"
            value={filterQuery}
            onChange={(e) => setFilterQuery(e.target.value)}
            placeholder="Filter visible DAG events & vector records..."
            className="w-full border border-slate-200 bg-slate-50 px-3 py-2 text-xs text-slate-900 focus:border-blue-600 focus:bg-white focus:outline-none"
          />
        </div>

        {lookupError && (
          <div className="text-xs text-red-700 lg:col-span-2">{lookupError}</div>
        )}
        {lookupResult && !lookupError && (
          <div className="space-y-2 border-t border-slate-100 pt-3 lg:col-span-2">
            <div className="flex flex-wrap items-center justify-between gap-2 font-mono text-xs text-emerald-700">
              <span>
                Transaction Match Loaded ({lookupResult.record ? "VectorRecord" : ""}{" "}
                {lookupResult.event ? "CanonicalEvent" : ""})
              </span>
              {lookupResult.statusLabel && <VerificationTag status={lookupResult.statusLabel} />}
            </div>
            <div className="grid grid-cols-5 gap-1 font-mono text-[10px]">
              {TX_LIFECYCLE_STAGES.map((stage, idx) => {
                const currentIdx = TX_LIFECYCLE_STAGES.indexOf(
                  (lookupResult.statusLabel ?? "").toUpperCase() as (typeof TX_LIFECYCLE_STAGES)[number],
                );
                const passed = currentIdx >= idx;
                return (
                  <div
                    key={stage}
                    className={`border px-2 py-1 text-center ${
                      passed
                        ? "border-emerald-300 bg-emerald-50 font-semibold text-emerald-900"
                        : "border-slate-200 bg-slate-50 text-slate-400"
                    }`}
                  >
                    {stage}
                  </div>
                );
              })}
            </div>
          </div>
        )}
      </div>

      {/* Interactive Event DAG SVG */}
      <section className="border border-slate-200 bg-white">
        <div className="flex flex-wrap items-center justify-between gap-2 border-b border-slate-200 px-5 py-3.5">
          <div className="flex items-center gap-2">
            <GitCommitHorizontal className="h-4 w-4 text-blue-600" />
            <div>
              <h2 className="text-sm font-semibold text-slate-900">
                Immutable Event Journal (Latest {dagLayout.nodes.length})
              </h2>
              <p className="text-xs text-slate-500">
                Hash-linked immutable events with certified consensus-height transitions. Evechain does not create a block for each transaction.
              </p>
            </div>
          </div>
          <button
            type="button"
            onClick={() => void loadPage(eventsOffset)}
            disabled={loadingMoreEvents}
            className="inline-flex items-center gap-1 border border-slate-200 bg-slate-50 px-2.5 py-1 text-xs font-medium text-slate-700 hover:bg-slate-100 disabled:opacity-50"
          >
            <RefreshCw className={`h-3 w-3 ${loadingMoreEvents ? "animate-spin" : ""}`} />
            <span>{loadingMoreEvents ? "Loading..." : "Load More Events"}</span>
          </button>
        </div>

        {dagLayout.nodes.length === 0 ? (
          <div className="px-5 py-6 text-xs text-slate-500">
            No canonical events available to plot in DAG view.
          </div>
        ) : (
          <div className="overflow-x-auto bg-slate-50/40 p-3">
            <svg viewBox="0 0 820 190" className="h-44 w-full min-w-[640px]" role="img" aria-label="Evechain immutable event journal visualization">
              {dagLayout.edges.map((edge) => (
                <line
                  key={edge.key}
                  x1={edge.x1}
                  y1={edge.y1}
                  x2={edge.x2}
                  y2={edge.y2}
                  stroke="#94a3b8"
                  strokeWidth={1.5}
                />
              ))}
              {dagLayout.nodes.map(({ ev, x, y }) => {
                const label = extractOperationLabel(ev.operation);
                const isGhost = ev.operation.type.startsWith("GHOST_");
                return (
                  <g
                    key={ev.event_hash}
                    onClick={() => {
                      setSelectedTitle(`Event #${ev.logical_clock} · ${label}`);
                      setSelectedPayload(ev);
                    }}
                    className="cursor-pointer"
                  >
                    <rect
                      x={x - 48}
                      y={y - 20}
                      width={96}
                      height={40}
                      rx={2}
                      fill={isGhost ? "#f1f5f9" : ev.certified ? "#ecfdf5" : "#ffffff"}
                      stroke={isGhost ? "#64748b" : ev.certified ? "#10b981" : "#cbd5e1"}
                      strokeWidth={1.2}
                      strokeDasharray={isGhost ? "4 2" : undefined}
                    />
                    <text x={x} y={y - 3} textAnchor="middle" className="fill-slate-900 font-mono text-[10px] font-semibold">
                      #{ev.logical_clock}
                    </text>
                    <text x={x} y={y + 11} textAnchor="middle" className="fill-slate-600 font-mono text-[8.5px]">
                      {isGhost ? "GHOST · " : ""}{label.slice(0, 14)}
                    </text>
                  </g>
                );
              })}
            </svg>
          </div>
        )}
      </section>

      <section className="border border-slate-200 bg-white">
        <div className="border-b border-slate-200 px-5 py-3.5">
          <h2 className="text-sm font-semibold text-slate-900">How the Evechain ledger is structured</h2>
          <p className="mt-1 text-xs text-slate-500">
            Transactions are immutable event records. Consensus certifies ordered state transitions; it does not wrap each transaction in a traditional block.
          </p>
        </div>
        <div className="grid grid-cols-1 divide-y divide-slate-200 md:grid-cols-3 md:divide-x md:divide-y-0">
          <div className="p-4">
            <p className="font-mono text-[10px] font-semibold tracking-wider text-slate-500">01 · IMMUTABLE JOURNAL</p>
            <p className="mt-2 text-xs font-semibold text-slate-900">Transaction and event records</p>
            <p className="mt-1 text-xs leading-5 text-slate-600">
              Each event commits to its payload, actor, entity, sequence, logical clock and before/after state commitments. Parent event hashes preserve journal ancestry.
            </p>
          </div>
          <div className="p-4">
            <p className="font-mono text-[10px] font-semibold tracking-wider text-slate-500">02 · CONSENSUS FINALITY</p>
            <p className="mt-2 text-xs font-semibold text-slate-900">Certified state transitions</p>
            <p className="mt-1 text-xs leading-5 text-slate-600">
              Signers approve a proposal at a consensus height with a quorum certificate. The certificate binds the ordered events and resulting state root.
            </p>
          </div>
          <div className="p-4">
            <p className="font-mono text-[10px] font-semibold tracking-wider text-slate-500">03 · DETERMINISTIC STATE</p>
            <p className="mt-2 text-xs font-semibold text-slate-900">Replay and verification roots</p>
            <p className="mt-1 text-xs leading-5 text-slate-600">
              Nodes replay the same events into state maps and compare the state root, event-history root, replay hash and certified checkpoints.
            </p>
          </div>
        </div>
        <div className="border-t border-slate-200 p-4">
          <p className="mb-2 font-mono text-[10px] font-semibold tracking-wider text-slate-500">RESOURCE AND GHOST COMMITMENTS</p>
          <div className="flex flex-wrap items-center gap-2 text-xs">
            {["Network", "Space", "Region", "Wallet", "Token"].map((item, index) => (
              <div key={item} className="flex items-center gap-2">
                <span className="border border-slate-300 bg-slate-50 px-3 py-2 font-medium text-slate-800">{item}</span>
                {index < 4 && <span aria-hidden="true" className="text-slate-400">→</span>}
              </div>
            ))}
            <span className="mx-1 text-slate-400">·</span>
            <span className="border border-dashed border-slate-500 bg-slate-100 px-3 py-2 font-medium text-slate-800">
              Ghost descriptor / commitment
            </span>
          </div>
          <p className="mt-3 max-w-4xl text-xs leading-5 text-slate-600">
            A Ghost descriptor and its commitment are anchored in Evechain's immutable state. The referenced resource or payload can remain off-chain (for example, in IPFS); the on-ledger anchor does not mean the full off-chain bytes are stored in the ledger. Dashed nodes in the journal mark Ghost creation events.
          </p>
        </div>
      </section>

      <div className="grid grid-cols-1 gap-6 xl:grid-cols-3">
        {/* Events & Records Tables */}
        <div className="space-y-6 xl:col-span-2">
          <section className="border border-slate-200 bg-white">
            <div className="flex items-center justify-between border-b border-slate-200 px-5 py-3.5">
              <h2 className="text-sm font-semibold text-slate-900">
                Canonical Event DAG ({filteredEvents.length})
              </h2>
              <span className="font-mono text-[11px] text-slate-500">
                Click any row to inspect payload &amp; signature
              </span>
            </div>
            <div className="max-h-80 overflow-auto">
              <table className="w-full border-collapse text-left text-xs">
                <thead className="sticky top-0 bg-slate-50">
                  <tr className="border-b border-slate-200 text-[11px] font-medium uppercase tracking-wider text-slate-500">
                    <th className="px-5 py-2.5">Clock</th>
                    <th className="px-4 py-2.5">Operation</th>
                    <th className="px-4 py-2.5">Event Hash</th>
                    <th className="px-4 py-2.5">Region / Kind</th>
                    <th className="px-4 py-2.5">Parents</th>
                    <th className="px-5 py-2.5 text-right">Timestamp</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-slate-100">
                  {filteredEvents.map((ev) => (
                    <tr
                      key={ev.event_hash}
                      onClick={() => {
                        setSelectedTitle(`Event #${ev.logical_clock} · ${extractOperationLabel(ev.operation)}`);
                        setSelectedPayload(ev);
                      }}
                      className="cursor-pointer hover:bg-blue-50/50"
                    >
                      <td className="px-5 py-2.5 font-mono tabular-nums text-slate-700">
                        #{ev.logical_clock}
                      </td>
                      <td className="px-4 py-2.5 font-mono font-medium text-slate-900">
                        {extractOperationLabel(ev.operation)}
                      </td>
                      <td className="px-4 py-2.5 font-mono text-slate-600">
                        {shortenHash(ev.event_hash, 12, 8)}
                      </td>
                      <td className="px-4 py-2.5 font-mono text-slate-500">
                        {ev.region_id
                          ? shortenHash(ev.region_id, 10, 6)
                          : ev.entity_kind ?? "—"}
                      </td>
                      <td className="px-4 py-2.5 font-mono tabular-nums text-slate-500">
                        {ev.parent_hashes.length === 0
                          ? "genesis"
                          : shortenHash(ev.parent_hashes[0], 8, 6)}
                      </td>
                      <td className="px-5 py-2.5 text-right font-mono tabular-nums text-slate-500">
                        {formatTimestampMs(ev.timestamp)}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </section>

          <section className="border border-slate-200 bg-white">
            <div className="border-b border-slate-200 px-5 py-3.5">
              <h2 className="text-sm font-semibold text-slate-900">
                Vector Transition Records ({filteredRecords.length})
              </h2>
            </div>
            <div className="max-h-72 overflow-auto">
              <table className="w-full border-collapse text-left text-xs">
                <thead className="sticky top-0 bg-slate-50">
                  <tr className="border-b border-slate-200 text-[11px] font-medium uppercase tracking-wider text-slate-500">
                    <th className="px-5 py-2.5">Record ID</th>
                    <th className="px-4 py-2.5">Operation</th>
                    <th className="px-4 py-2.5">Vector ID</th>
                    <th className="px-5 py-2.5 text-right">Proof</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-slate-100">
                  {filteredRecords.map((rec) => (
                    <tr
                      key={rec.recordId}
                      onClick={() => {
                        setSelectedTitle(`Record ${shortenHash(rec.recordId, 10, 6)}`);
                        setSelectedPayload(rec);
                      }}
                      className="cursor-pointer hover:bg-blue-50/50"
                    >
                      <td className="px-5 py-2.5 font-mono text-slate-700">
                        {shortenHash(rec.recordId, 12, 8)}
                      </td>
                      <td className="px-4 py-2.5 font-mono font-medium text-slate-900">
                        {String(
                          (rec.parameters as Record<string, unknown> | undefined)?.custom_operation ??
                            rec.operation,
                        )}
                      </td>
                      <td className="px-4 py-2.5 font-mono text-slate-600">
                        {shortenHash(rec.vectorId, 10, 6)}
                      </td>
                      <td className="px-5 py-2.5 text-right font-mono text-slate-500">
                        {shortenHash(rec.proof, 8, 6)}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </section>

          {/* Deterministic Entity State Reconstruction Verifier */}
          <section className="border border-slate-200 bg-white">
            <div className="border-b border-slate-200 px-5 py-3.5">
              <h2 className="text-sm font-semibold text-slate-900">
                Entity State Reconstruction Verifier (/v1/reconstruction/verify)
              </h2>
              <p className="text-xs text-slate-500">
                Replays canonical ledger events from genesis for a single entity and compares live vs reconstructed state digests
              </p>
            </div>
            <form onSubmit={handleReconstruct} className="grid grid-cols-1 gap-3 p-5 text-xs sm:grid-cols-4">
              <select
                value={reconKind}
                onChange={(e) => setReconKind(e.target.value)}
                className="border border-slate-300 bg-white px-2.5 py-2 font-mono text-xs"
              >
                <option value="wallet">wallet</option>
                <option value="token">token</option>
                <option value="region">region</option>
                <option value="space">space</option>
                <option value="contract">contract</option>
                <option value="loan">loan</option>
                <option value="participant">participant</option>
                <option value="node">node</option>
              </select>
              <input
                type="text"
                required
                value={reconId}
                onChange={(e) => setReconId(e.target.value)}
                placeholder="Entity ID (e.g. wlt_... or tok_...)"
                className="border border-slate-300 px-3 py-2 font-mono text-xs sm:col-span-2"
              />
              <button
                type="submit"
                disabled={reconLoading}
                className="bg-slate-900 px-3 py-2 font-medium text-white hover:bg-slate-800 disabled:opacity-50"
              >
                {reconLoading ? "Replaying..." : "Verify Reconstruction"}
              </button>
            </form>
            {reconError && <div className="px-5 pb-4 text-xs text-red-700">{reconError}</div>}
            {reconReport && (
              <div className="border-t border-slate-200 bg-slate-50/60 px-5 py-4 text-xs">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <span className="font-mono font-semibold text-slate-900">
                    {reconReport.entity_kind} · {reconReport.entity_id}
                  </span>
                  <VerificationTag status={reconReport.verified ? "VERIFIED" : "INVALID"} />
                </div>
                <div className="mt-2 space-y-1 font-mono text-[11px] text-slate-600">
                  <div>
                    Events: {reconReport.entity_event_count} entity / {reconReport.total_events_replayed} total
                  </div>
                  <div className="flex flex-wrap items-center gap-2">
                    <span>Live Hash:</span>
                    <HashChip value={reconReport.live_hash} head={12} tail={8} />
                    <span>Reconstructed:</span>
                    <HashChip value={reconReport.reconstructed_hash} head={12} tail={8} />
                  </div>
                </div>
              </div>
            )}
          </section>
        </div>

        {/* Right Detail & Snapshots Column */}
        <div className="space-y-6">
          <section className="border border-slate-200 bg-white">
            <div className="border-b border-slate-200 px-5 py-3.5">
              <h3 className="text-sm font-semibold text-slate-900">{selectedTitle}</h3>
            </div>
            <pre className="max-h-96 overflow-auto bg-slate-950 p-4 font-mono text-[11px] leading-relaxed text-slate-200">
              {selectedPayload ? JSON.stringify(selectedPayload, null, 2) : "Select an event or record"}
            </pre>
          </section>

          <section className="border border-slate-200 bg-white">
            <div className="flex items-center justify-between border-b border-slate-200 px-5 py-3.5">
              <div>
                <h3 className="text-sm font-semibold text-slate-900">
                  Quorum Certificates &amp; Snapshots ({snapshots.length})
                </h3>
                <p className="text-[11px] text-slate-500">Canonical state checkpoints</p>
              </div>
              <button
                type="button"
                onClick={handleSnapshot}
                disabled={busyAction !== null}
                className="inline-flex items-center gap-1 border border-slate-200 bg-slate-50 px-2.5 py-1.5 text-xs font-medium text-slate-800 hover:bg-slate-100"
              >
                <ShieldCheck className="h-3.5 w-3.5 text-blue-600" />
                {busyAction === "snapshot" ? "Checking..." : "Refresh"}
              </button>
            </div>
            {snapshots.length === 0 ? (
              <div className="px-5 py-4 text-xs text-slate-500">No certificates or snapshots saved yet.</div>
            ) : (
              <div className="max-h-48 divide-y divide-slate-100 overflow-auto px-5 text-xs">
                {snapshots.map((snap) => (
                  <div
                    key={snap.snapshot_id}
                    onClick={() => {
                      setSelectedTitle(`Snapshot ${shortenHash(snap.snapshot_id, 10, 6)}`);
                      setSelectedPayload(snap);
                    }}
                    className="cursor-pointer py-2.5 hover:text-blue-600"
                  >
                    <div className="font-mono font-medium text-slate-800">
                      {shortenHash(snap.snapshot_id, 14, 10)}
                    </div>
                    <div className="font-mono text-[11px] text-slate-500">
                      {snap.verification_status ?? "UNAVAILABLE"} · events={snap.event_count} · clock={snap.logical_clock} ·{" "}
                      {formatTimestampMs(snap.created_at)}
                    </div>
                  </div>
                ))}
              </div>
            )}

            <form
              onSubmit={handleBackup}
              className="space-y-2 border-t border-slate-200 bg-slate-50/70 p-4 text-xs"
            >
              <label className="block text-[11px] font-medium uppercase tracking-wider text-slate-500">
                WAL &amp; Checkpoint Backup (Admin Auth)
              </label>
              <input
                type="password"
                value={adminToken}
                onChange={(e) => onAdminTokenChange(e.target.value)}
                placeholder="X-Admin-Token (Server Admin Token)"
                className="w-full border border-slate-300 bg-white px-2.5 py-1.5 font-mono text-xs focus:border-blue-600 focus:outline-none"
              />
              <div className="flex gap-2">
                <input
                  type="text"
                  value={backupFilename}
                  onChange={(e) => setBackupFilename(e.target.value)}
                  placeholder="evechain-backup.db (optional)"
                  className="min-w-0 flex-1 border border-slate-300 bg-white px-2.5 py-1.5 font-mono text-xs focus:border-blue-600 focus:outline-none"
                />
                <button
                  type="submit"
                  disabled={busyAction !== null}
                  className="inline-flex items-center gap-1 whitespace-nowrap border border-slate-300 bg-white px-3 py-1.5 text-xs font-medium text-slate-800 hover:bg-slate-100"
                >
                  <Database className="h-3.5 w-3.5" />
                  {busyAction === "backup" ? "Writing..." : "Backup"}
                </button>
              </div>
            </form>
          </section>
        </div>
      </div>
    </div>
  );
}
