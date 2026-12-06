"use client";

import { useEffect, useMemo, useState } from "react";
import { Activity, Pause, Play, Radio } from "lucide-react";
import { extractOperationLabel, formatTimestampMs, shortenHash } from "@/lib/format";
import { HashChip, VerificationTag } from "./StatusBadge";
import type { CanonicalEventDto } from "@/lib/types";

interface ActivityPanelProps {
  events: CanonicalEventDto[];
  onRefresh: () => Promise<void>;
}

export function ActivityPanel({ events, onRefresh }: ActivityPanelProps) {
  const [kindFilter, setKindFilter] = useState("ALL");
  const [opFilter, setOpFilter] = useState("ALL");
  const [query, setQuery] = useState("");
  const [livePolling, setLivePolling] = useState(false);
  const [selectedEvent, setSelectedEvent] = useState<CanonicalEventDto | null>(null);

  useEffect(() => {
    if (!livePolling) return;
    const timer = setInterval(() => {
      void onRefresh();
    }, 5000);
    return () => clearInterval(timer);
  }, [livePolling, onRefresh]);

  const entityKinds = useMemo(() => {
    const set = new Set<string>();
    for (const ev of events) {
      if (ev.entity_kind) set.add(ev.entity_kind.toUpperCase());
    }
    return ["ALL", ...Array.from(set).sort()];
  }, [events]);

  const operations = useMemo(() => {
    const set = new Set<string>();
    for (const ev of events) {
      set.add(extractOperationLabel(ev.operation));
    }
    return ["ALL", ...Array.from(set).sort()];
  }, [events]);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    return [...events].reverse().filter((ev) => {
      if (kindFilter !== "ALL" && (ev.entity_kind ?? "").toUpperCase() !== kindFilter) {
        return false;
      }
      if (opFilter !== "ALL" && extractOperationLabel(ev.operation) !== opFilter) {
        return false;
      }
      if (!q) return true;
      return (
        ev.event_id.toLowerCase().includes(q) ||
        ev.event_hash.toLowerCase().includes(q) ||
        ev.entity_id.toLowerCase().includes(q) ||
        ev.actor_public_key.toLowerCase().includes(q)
      );
    });
  }, [events, kindFilter, opFilter, query]);

  return (
    <div className="space-y-6">
      {/* Stream Mode & Filters */}
      <section className="border border-slate-200 bg-white p-4">
        <div className="flex flex-wrap items-center justify-between gap-3 border-b border-slate-100 pb-3">
          <div className="flex items-center gap-2">
            <Activity className="h-4 w-4 text-blue-600" />
            <div>
              <h2 className="text-sm font-semibold text-slate-900">Network Activity Stream</h2>
              <p className="text-xs text-slate-500">
                Mode:{" "}
                <span className="font-mono font-semibold text-slate-800">
                  {livePolling ? "LIVE POLLING (5s)" : "HISTORICAL SNAPSHOT"}
                </span>
                {" · "}
                {filtered.length} matching events
              </p>
            </div>
          </div>

          <button
            type="button"
            onClick={() => setLivePolling((p) => !p)}
            className={`inline-flex items-center gap-1.5 border px-3 py-1.5 text-xs font-medium ${
              livePolling
                ? "border-emerald-300 bg-emerald-50 text-emerald-800"
                : "border-slate-300 bg-white text-slate-700 hover:bg-slate-50"
            }`}
          >
            {livePolling ? <Pause className="h-3.5 w-3.5" /> : <Play className="h-3.5 w-3.5" />}
            <span>{livePolling ? "Pause Live Poll" : "Enable Live Poll"}</span>
          </button>
        </div>

        <div className="mt-3 grid grid-cols-1 gap-3 md:grid-cols-4">
          <input
            type="search"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="Filter by entity ID, actor pubkey, event hash..."
            className="border border-slate-300 px-3 py-2 font-mono text-xs focus:border-blue-600 focus:outline-none md:col-span-2"
          />
          <select
            value={kindFilter}
            onChange={(e) => setKindFilter(e.target.value)}
            className="border border-slate-300 bg-white px-2.5 py-2 text-xs focus:border-blue-600 focus:outline-none"
          >
            {entityKinds.map((k) => (
              <option key={k} value={k}>
                Kind: {k}
              </option>
            ))}
          </select>
          <select
            value={opFilter}
            onChange={(e) => setOpFilter(e.target.value)}
            className="border border-slate-300 bg-white px-2.5 py-2 text-xs focus:border-blue-600 focus:outline-none"
          >
            {operations.map((o) => (
              <option key={o} value={o}>
                Op: {o}
              </option>
            ))}
          </select>
        </div>
      </section>

      <div className="grid grid-cols-1 gap-6 xl:grid-cols-3">
        <section className="border border-slate-200 bg-white xl:col-span-2">
          <div className="max-h-[540px] overflow-auto">
            <table className="w-full border-collapse text-left text-xs">
              <thead className="sticky top-0 bg-slate-50">
                <tr className="border-b border-slate-200 text-[11px] font-medium uppercase tracking-wider text-slate-500">
                  <th className="px-4 py-2.5">Clock</th>
                  <th className="px-4 py-2.5">Operation</th>
                  <th className="px-4 py-2.5">Entity</th>
                  <th className="px-4 py-2.5">Actor</th>
                  <th className="px-4 py-2.5">Status</th>
                  <th className="px-4 py-2.5 text-right">Time</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-slate-100">
                {filtered.length === 0 ? (
                  <tr>
                    <td colSpan={6} className="px-5 py-8 text-center text-slate-500">
                      No matching network activity events.
                    </td>
                  </tr>
                ) : (
                  filtered.map((ev) => (
                    <tr
                      key={ev.event_hash || ev.event_id}
                      onClick={() => setSelectedEvent(ev)}
                      className={`cursor-pointer hover:bg-blue-50/40 ${
                        selectedEvent?.event_hash === ev.event_hash ? "bg-blue-50/40" : ""
                      }`}
                    >
                      <td className="px-4 py-2.5 font-mono tabular-nums text-slate-700">
                        #{ev.logical_clock}
                      </td>
                      <td className="px-4 py-2.5 font-mono font-medium text-slate-900">
                        {extractOperationLabel(ev.operation)}
                      </td>
                      <td className="px-4 py-2.5 font-mono text-slate-600">
                        <span className="text-slate-400">{ev.entity_kind ?? "entity"}:</span>
                        {shortenHash(ev.entity_id, 10, 6)}
                      </td>
                      <td className="px-4 py-2.5 font-mono text-slate-500">
                        {shortenHash(ev.actor_public_key, 8, 6)}
                      </td>
                      <td className="px-4 py-2.5">
                        <VerificationTag status={ev.verification_status ?? (ev.certified ? "VERIFIED" : "UNVERIFIED")} />
                      </td>
                      <td className="px-4 py-2.5 text-right font-mono tabular-nums text-slate-500">
                        {formatTimestampMs(ev.timestamp)}
                      </td>
                    </tr>
                  ))
                )}
              </tbody>
            </table>
          </div>
        </section>

        <section className="border border-slate-200 bg-white">
          <div className="flex items-center justify-between border-b border-slate-200 px-5 py-3.5">
            <div className="flex items-center gap-2">
              <Radio className="h-4 w-4 text-slate-700" />
              <h3 className="text-sm font-semibold text-slate-900">Event Payload</h3>
            </div>
            {selectedEvent && <VerificationTag status={selectedEvent.verification_status} />}
          </div>
          {selectedEvent ? (
            <div className="space-y-3 p-4 text-xs">
              <div className="divide-y divide-slate-100 border border-slate-200">
                <div className="flex items-center justify-between px-3 py-2">
                  <span className="text-slate-500">Event Hash</span>
                  <HashChip value={selectedEvent.event_hash} head={10} tail={6} />
                </div>
                <div className="flex items-center justify-between px-3 py-2">
                  <span className="text-slate-500">Entity ID</span>
                  <HashChip value={selectedEvent.entity_id} head={10} tail={6} />
                </div>
                <div className="flex items-center justify-between px-3 py-2">
                  <span className="text-slate-500">Actor</span>
                  <HashChip value={selectedEvent.actor_public_key} head={10} tail={6} />
                </div>
              </div>
              <pre className="max-h-96 overflow-auto bg-slate-950 p-3.5 font-mono text-[11px] leading-relaxed text-emerald-100">
                {JSON.stringify(selectedEvent, null, 2)}
              </pre>
            </div>
          ) : (
            <div className="p-5 text-xs text-slate-500">
              Select any event row to inspect its canonical payload, parent hashes, and certification status.
            </div>
          )}
        </section>
      </div>
    </div>
  );
}
