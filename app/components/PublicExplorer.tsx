"use client";

import { useEffect, useMemo, useRef, useState } from "react";
import {
  Activity, ArrowUpRight, Blocks, ChevronRight, CircleAlert,
  CircleDot, Compass, Database, Globe2, Layers3,
  Network, RefreshCw, Search, ShieldCheck, X,
} from "lucide-react";

type JsonObject = Record<string, unknown>;
type NetworkProfile = "BETA" | "LIVE";
type Snapshot = {
  reachable: boolean;
  configured?: boolean;
  endpoint: string | null;
  data: JsonObject | null;
  error?: string;
  profile: NetworkProfile;
  network_id?: string | null;
  genesis_commitment?: string | null;
  identity_verified?: boolean;
  manifest_hash?: string;
  healthy_providers?: number;
  independent_operators?: number;
  provider_height?: number;
  highest_provider_height?: number;
  provider_behind?: boolean;
  finality_verified?: boolean;
};

type SearchHit = { category: string; id: string; title: string; subtitle: string; tab: string; exact: boolean };

type Props = {
  initialSnapshot: Snapshot;
  initialProfile: NetworkProfile;
  initialTab?: string;
  initialFocusId?: string;
};

type Section =
  | "overview" | "infrastructure" | "structure" | "economy"
  | "web4" | "ledger" | "verification";

const SECTIONS: Array<{ id: Section; label: string; icon: typeof Activity }> = [
  { id: "overview", label: "Overview", icon: Activity },
  { id: "infrastructure", label: "Network", icon: Network },
  { id: "structure", label: "Spaces & Regions", icon: Layers3 },
  { id: "economy", label: "Vector Economy", icon: Blocks },
  { id: "web4", label: "Web4", icon: Globe2 },
  { id: "ledger", label: "Ledger", icon: Database },
  { id: "verification", label: "Verification", icon: ShieldCheck },
];

const object = (value: unknown): JsonObject =>
  value !== null && typeof value === "object" && !Array.isArray(value)
    ? value as JsonObject
    : {};

const list = (source: JsonObject | null, key: string): JsonObject[] => {
  const value = source?.[key];
  return Array.isArray(value) ? value.filter((item): item is JsonObject =>
    item !== null && typeof item === "object" && !Array.isArray(item)
  ) : [];
};

const text = (value: unknown, fallback = "—"): string =>
  value === null || value === undefined || value === "" ? fallback : String(value);

const compact = (value: string, limit = 26): string =>
  value.length <= limit ? value : value.slice(0, 12) + "…" + value.slice(-8);

const getId = (row: JsonObject): string =>
  text(row.event_id ?? row.event_hash ?? row.entity_id ?? row.person_id ?? row.agent_id ??
    row.participant_id ?? row.node_id ?? row.wallet_id ?? row.token_id ?? row.space_id ??
    row.region_id ?? row.contract_id ?? row.loan_id ?? row.program_id ?? row.economy_id ??
    row.transaction_id ?? row.tx_id ?? row.snapshot_id ?? row.id, "record");

const primary = (row: JsonObject): string =>
  text(row.name ?? row.display_name ?? row.label ?? row.symbol ??
    row.operation_type ?? row.event_type ?? row.kind ??
    row.entity_kind ?? row.node_id ?? row.wallet_id ?? row.token_id ??
    row.space_id ?? row.region_id ?? row.event_id ?? row.id, "Network record");

const secondary = (row: JsonObject): string =>
  text(row.id ?? row.event_id ?? row.event_hash ?? row.node_id ?? row.participant_id ??
    row.person_id ?? row.agent_id ?? row.economy_id ?? row.owner_pubkey ?? row.public_key ??
    row.wallet_id ?? row.token_id ?? row.space_id ?? row.region_id, "");

const statusOf = (row: JsonObject): string =>
  text(row.status ?? row.state ?? (typeof row.active === "boolean"
    ? (row.active ? "ACTIVE" : "INACTIVE") : row.visibility), "");

const asNumber = (value: unknown): number | null => {
  if (typeof value === "number" && Number.isFinite(value)) return value;
  if (typeof value === "string" && value.trim() !== "") {
    const parsed = Number(value);
    return Number.isFinite(parsed) ? parsed : null;
  }
  return null;
};

const countLabel = (value: unknown): string =>
  typeof value === "number" ? value.toLocaleString() : "—";

const timeLabel = (value: unknown): string => {
  const raw = asNumber(value);
  if (raw === null) return "Time unavailable";
  const date = new Date(raw < 1_000_000_000_000 ? raw * 1000 : raw);
  return Number.isNaN(date.getTime()) ? "Time unavailable" :
    new Intl.DateTimeFormat(undefined, {
      year: "numeric", month: "short", day: "2-digit",
      hour: "2-digit", minute: "2-digit", second: "2-digit",
    }).format(date);
};

function StateTag({ value }: { value: string }) {
  const normalized = value.toUpperCase();
  const good = ["VERIFIED", "HEALTHY", "ACTIVE", "CONNECTED", "FINALIZED", "VALID"].includes(normalized);
  const bad = ["INVALID", "UNHEALTHY", "DISCONNECTED", "FAILED", "REJECTED"].includes(normalized);
  return (
    <span className={"inline-flex items-center gap-1.5 rounded-full border px-2.5 py-1 text-[10px] font-semibold tracking-wide " +
      (good ? "border-emerald-200 bg-emerald-50 text-emerald-700" :
        bad ? "border-rose-200 bg-rose-50 text-rose-700" :
          "border-slate-200 bg-slate-50 text-slate-600")}>
      <span className={"h-1.5 w-1.5 rounded-full " +
        (good ? "bg-emerald-500" : bad ? "bg-rose-500" : "bg-slate-400")} />
      {value || "UNKNOWN"}
    </span>
  );
}

function Metric({ label, value, note, icon: Icon }: {
  label: string; value: string; note: string; icon: typeof Activity;
}) {
  return (
    <div className="rounded-2xl border border-slate-200 bg-white p-4 shadow-[0_1px_2px_rgba(15,23,42,0.03)]">
      <div className="flex items-center justify-between">
        <span className="text-xs font-medium text-slate-500">{label}</span>
        <Icon className="h-4 w-4 text-slate-400" />
      </div>
      <div className="mt-3 text-2xl font-semibold tracking-tight text-slate-950">{value}</div>
      <div className="mt-1 text-[11px] text-slate-400">{note}</div>
    </div>
  );
}

function RecordList({ title, description, items, empty, onSelect }: {
  title: string;
  description: string;
  items: JsonObject[];
  empty: string;
  onSelect: (item: JsonObject) => void;
}) {
  return (
    <section className="overflow-hidden rounded-2xl border border-slate-200 bg-white">
      <div className="border-b border-slate-100 px-5 py-4">
        <div className="flex items-center justify-between gap-3">
          <h2 className="text-sm font-semibold text-slate-900">{title}</h2>
          <span className="font-mono text-[11px] text-slate-400">{items.length.toLocaleString()}</span>
        </div>
        <p className="mt-1 text-xs text-slate-500">{description}</p>
      </div>
      {items.length === 0 ? (
        <div className="px-5 py-10 text-center text-xs leading-6 text-slate-500">{empty}</div>
      ) : (
        <div className="divide-y divide-slate-100">
          {items.slice(0, 12).map((item, index) => {
            const state = statusOf(item);
            const id = getId(item) + ":" + index;
            return (
              <button key={id} type="button" onClick={() => onSelect(item)}
                className="flex w-full items-center gap-3 px-5 py-3.5 text-left transition hover:bg-slate-50">
                <div className="grid h-9 w-9 shrink-0 place-items-center rounded-xl bg-slate-100 text-slate-500">
                  <CircleDot className="h-4 w-4" />
                </div>
                <div className="min-w-0 flex-1">
                  <div className="truncate text-xs font-semibold text-slate-800">{primary(item)}</div>
                  <div className="mt-1 truncate font-mono text-[10px] text-slate-400">{secondary(item) || "Identifier not exposed"}</div>
                </div>
                {state ? <span className="hidden sm:inline-flex"><StateTag value={state} /></span> : null}
                <ChevronRight className="h-4 w-4 shrink-0 text-slate-300" />
              </button>
            );
          })}
        </div>
      )}
    </section>
  );
}

function EventList({ events, onSelect, onLoadOlder, loadingOlder, hasOlder }: {
  events: JsonObject[];
  onSelect: (event: JsonObject) => void;
  onLoadOlder?: () => void;
  loadingOlder?: boolean;
  hasOlder?: boolean;
}) {
  return (
    <section className="overflow-hidden rounded-2xl border border-slate-200 bg-white">
      <div className="flex items-center justify-between border-b border-slate-100 px-5 py-4">
        <div>
          <h2 className="text-sm font-semibold text-slate-900">Canonical activity</h2>
          <p className="mt-1 text-xs text-slate-500">Committed ledger events observed from the selected network</p>
        </div>
        <span className="rounded-full bg-slate-100 px-2.5 py-1 text-[10px] font-semibold text-slate-600">
          {events.length.toLocaleString()} loaded
        </span>
      </div>
      {events.length === 0 ? (
        <div className="px-5 py-10 text-center text-xs leading-6 text-slate-500">
          No ledger events are currently available from this endpoint. This is not interpreted as an empty network.
        </div>
      ) : (
        <div className="divide-y divide-slate-100">
          {events.slice(0, 14).map((event, index) => {
            const eventId = getId(event) + ":" + index;
            const kind = text(event.event_type ?? event.operation_type ??
              object(event.operation).type ?? event.kind, "Ledger event");
            const height = event.height ?? event.sequence ?? event.logical_clock;
            const actor = text(event.actor_public_key ?? event.actor_pubkey ??
              event.owner_pubkey ?? object(event.payload).actor, "");
            return (
              <button key={eventId} type="button" onClick={() => onSelect(event)}
                className="flex w-full items-center gap-3 px-5 py-3.5 text-left hover:bg-slate-50">
                <div className="grid h-9 w-9 shrink-0 place-items-center rounded-xl bg-blue-50 text-blue-700">
                  <Activity className="h-4 w-4" />
                </div>
                <div className="min-w-0 flex-1">
                  <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
                    <span className="text-xs font-semibold text-slate-800">{kind}</span>
                    {height !== undefined ? <span className="font-mono text-[10px] text-slate-400">height {String(height)}</span> : null}
                  </div>
                  <div className="mt-1 truncate font-mono text-[10px] text-slate-400">
                    {compact(text(event.event_hash ?? event.event_id ?? event.tx_id, "Event identifier unavailable"), 42)}
                    {actor ? " · " + compact(actor, 24) : ""}
                  </div>
                </div>
                <span className="hidden text-[10px] text-slate-400 md:block">{timeLabel(event.timestamp_ms ?? event.timestamp)}</span>
                <ChevronRight className="h-4 w-4 shrink-0 text-slate-300" />
              </button>
            );
          })}
        </div>
      )}
      {hasOlder && onLoadOlder ? (
        <div className="border-t border-slate-100 px-5 py-3 text-center">
          <button type="button" onClick={onLoadOlder} disabled={loadingOlder}
            className="rounded-lg px-3 py-2 text-[11px] font-semibold text-slate-600 hover:bg-slate-50 disabled:opacity-50">
            {loadingOlder ? "Loading older events…" : "Load older events"}
          </button>
        </div>
      ) : null}
    </section>
  );
}

export function PublicExplorer({
  initialSnapshot,
  initialProfile,
  initialTab,
  initialFocusId,
}: Props) {
  const [snapshot, setSnapshot] = useState(initialSnapshot);
  const [profile, setProfile] = useState<NetworkProfile>(initialProfile);
  const [section, setSection] = useState<Section>(
    SECTIONS.some((item) => item.id === initialTab) ? initialTab as Section : "overview"
  );
  const [query, setQuery] = useState("");
  const [remoteSearchHits, setRemoteSearchHits] = useState<SearchHit[]>([]);
  const [searchHint, setSearchHint] = useState("");
  const [searchLoading, setSearchLoading] = useState(false);
  const [web4Summary, setWeb4Summary] = useState<JsonObject | null>(null);
  const [deecoEconomies, setDeecoEconomies] = useState<JsonObject[]>([]);
  const [events, setEvents] = useState<JsonObject[]>([]);
  const eventCursor = useRef<number | null>(null);
  const firstEventOffset = useRef<number | null>(null);
  const [hasOlderEvents, setHasOlderEvents] = useState(false);
  const [loadingOlderEvents, setLoadingOlderEvents] = useState(false);
  const [streamState, setStreamState] = useState<"STARTING" | "FOLLOWING" | "UNAVAILABLE">("STARTING");
  const [refreshing, setRefreshing] = useState(false);
  const [detail, setDetail] = useState<{ kind: string; value: JsonObject } | null>(null);
  const [verification, setVerification] = useState<JsonObject | null>(null);
  const [verifying, setVerifying] = useState(false);
  const [feedError, setFeedError] = useState("");

  const data = snapshot.data;
  const info = object(data?.network_info);
  const status = object(data?.status);
  const health = object(data?.health);
  const consensus = object(data?.consensus);
  const proofs = object(data?.proofs);
  const replay = object(data?.replay);

  const nodes = list(data, "nodes");
  const peers = list(data, "peers");
  const participants = list(data, "participants");
  const spaces = list(data, "spaces");
  const regions = list(data, "regions");
  const wallets = list(data, "wallets");
  const tokens = list(data, "tokens");
  const balances = list(data, "balances");
  const contracts = list(data, "contracts");
  const loans = list(data, "loans");
  const programs = list(data, "programs");
  const certificates = list(data, "certificates");
  const web4Entities = list(data, "entities");
  const web4Agents = list(data, "agents");
  const capabilityGrants = list(data, "capability_grants");

  const allRecords = useMemo(() => [
    ...nodes, ...peers, ...participants, ...spaces, ...regions, ...wallets,
    ...tokens, ...balances, ...contracts, ...loans, ...programs, ...certificates,
    ...web4Entities, ...web4Agents, ...capabilityGrants, ...deecoEconomies,
  ], [nodes, peers, participants, spaces, regions, wallets, tokens, balances,
    contracts, loans, programs, certificates, web4Entities, web4Agents, capabilityGrants, deecoEconomies]);

  const searchResults = useMemo(() => {
    const normalized = query.trim().toLowerCase();
    if (!normalized) return [];
    return allRecords.filter((row) => JSON.stringify(row).toLowerCase().includes(normalized)).slice(0, 30);
  }, [allRecords, query]);

  const displayedSearchResults = useMemo(() => {
    const hits = remoteSearchHits.map((hit) => ({
      id: hit.id,
      title: hit.title,
      subtitle: hit.subtitle,
      category: hit.category,
      exact: hit.exact,
    }));
    const seen = new Set(hits.map((hit) => hit.id));
    for (const row of searchResults) {
      const id = getId(row);
      if (!seen.has(id)) {
        seen.add(id);
        hits.push({
          id,
          title: primary(row),
          subtitle: secondary(row),
          category: "record",
          exact: false,
        });
      }
    }
    return hits.slice(0, 40);
  }, [remoteSearchHits, searchResults]);


  const networkId = text(info.network_id ?? status.network_id ?? snapshot.network_id);
  const genesis = text(info.genesis_commitment ?? status.genesis_commitment ?? snapshot.genesis_commitment);
  const networkHeight = asNumber(info.height ?? status.height ?? consensus.height);
  const eventRoot = text(data?.event_history_root ?? proofs.event_history_root);
  const rawStateRoot = info.state_root ?? data?.state_root ?? proofs.state_root;
  const stateRoot = text(object(rawStateRoot).root_hash ?? rawStateRoot);
  const healthState = health.healthy === true ? "HEALTHY" :
    health.healthy === false ? "UNHEALTHY" : "UNKNOWN";
  const connected = snapshot.reachable && snapshot.identity_verified === true;

  useEffect(() => {
    const term = query.trim();
    if (!connected || !term) {
      setRemoteSearchHits([]);
      setSearchHint("");
      setSearchLoading(false);
      return;
    }
    const controller = new AbortController();
    const timer = window.setTimeout(async () => {
      setSearchLoading(true);
      try {
        const url = new URL("/api/search", window.location.origin);
        url.searchParams.set("q", term);
        url.searchParams.set("network", profile.toLowerCase());
        const response = await fetch(url.toString(), {
          cache: "no-store",
          signal: controller.signal,
        });
        const payload = await response.json() as JsonObject;
        if (!response.ok || payload.reachable === false) {
          throw new Error(text(payload.error, "Global search is unavailable"));
        }
        const hits = Array.isArray(payload.results)
          ? payload.results.filter((hit): hit is SearchHit =>
              hit !== null && typeof hit === "object" &&
              typeof (hit as SearchHit).id === "string")
          : [];
        setRemoteSearchHits(hits);
        setSearchHint(text(payload.hint, ""));
      } catch (error) {
        if (!controller.signal.aborted) {
          setRemoteSearchHits([]);
          setSearchHint(error instanceof Error ? error.message : "Global search failed");
        }
      } finally {
        if (!controller.signal.aborted) setSearchLoading(false);
      }
    }, 250);
    return () => {
      window.clearTimeout(timer);
      controller.abort();
    };
  }, [query, profile, connected]);

  useEffect(() => {
    if (!connected) {
      setWeb4Summary(null);
      return;
    }
    const controller = new AbortController();
    const loadSummary = async () => {
      try {
        const url = new URL("/api/web4/summary", window.location.origin);
        url.searchParams.set("network", profile.toLowerCase());
        const response = await fetch(url.toString(), {
          cache: "no-store",
          signal: controller.signal,
        });
        const payload = await response.json() as JsonObject;
        if (!response.ok) throw new Error(text(payload.error, "Web4 summary unavailable"));
        if (payload.network_id !== networkId) {
          throw new Error("Web4 summary did not prove the selected network identity.");
        }
        if (!controller.signal.aborted) setWeb4Summary(payload);
      } catch {
        if (!controller.signal.aborted) setWeb4Summary(null);
      }
    };
    void loadSummary();
    return () => controller.abort();
  }, [profile, connected, networkId]);
  
  useEffect(() => {
    if (!connected) {
      setDeecoEconomies([]);
      return;
    }
    const controller = new AbortController();
    const loadEconomies = async () => {
      try {
        const url = new URL("/api/deeco", window.location.origin);
        url.searchParams.set("network", profile.toLowerCase());
        const response = await fetch(url.toString(), {
          cache: "no-store",
          signal: controller.signal,
        });
        const payload = await response.json() as JsonObject;
        if (!response.ok) throw new Error(text(payload.error, "DeEco records unavailable"));
        const values = Array.isArray(payload.economies)
          ? payload.economies.filter((item): item is JsonObject =>
              item !== null && typeof item === "object" && !Array.isArray(item))
          : [];
        if (!controller.signal.aborted) setDeecoEconomies(values);
      } catch {
        if (!controller.signal.aborted) setDeecoEconomies([]);
      }
    };
    void loadEconomies();
    return () => controller.abort();
  }, [profile, connected]);


  useEffect(() => {
    if (!connected) {
      eventCursor.current = null;
      firstEventOffset.current = null;
      setHasOlderEvents(false);
      setEvents([]);
      setStreamState("UNAVAILABLE");
      return;
    }
    let stopped = false;
    

    const syncPage = async (offset: number | null) => {
      const url = new URL("/api/events", window.location.origin);
      url.searchParams.set("network", profile.toLowerCase());
      url.searchParams.set("limit", "100");
      if (offset === null) url.searchParams.set("tail", "true");
      else url.searchParams.set("offset", String(offset));

      const response = await fetch(url.toString(), { cache: "no-store" });
      const payload = await response.json() as JsonObject;
      if (!response.ok || !Array.isArray(payload.events)) {
        throw new Error(text(payload.error, "Ledger event endpoint unavailable"));
      }
      if (payload.network_id !== networkId) {
        throw new Error("The event endpoint did not prove the selected network identity; events were not indexed.");
      }
      const pageEvents = (payload.events as unknown[]).filter((value): value is JsonObject =>
        value !== null && typeof value === "object" && !Array.isArray(value)
      );
      if (stopped) return;
      setEvents((current) => {
        const combined = [...current, ...pageEvents];
        const seen = new Set<string>();
        return combined.filter((event) => {
          const key = text(event.event_hash ?? event.event_id ??
            event.id ?? event.sequence ?? JSON.stringify(event));
          if (seen.has(key)) return false;
          seen.add(key);
          return true;
        }).slice(-500);
      });
      const pageOffset = asNumber(payload.offset) ?? 0;
      const count = asNumber(payload.count) ?? pageEvents.length;
      if (firstEventOffset.current === null) {
        firstEventOffset.current = pageOffset;
        setHasOlderEvents(pageOffset > 0);
      }
      eventCursor.current = pageOffset + count;
      setStreamState("FOLLOWING");
      setFeedError("");
      return {
        hasMore: payload.has_more === true,
        nextOffset: asNumber(payload.next_offset) ?? pageOffset + count,
      };
    };

    const sync = async () => {
      try {
        let next = eventCursor.current;
        let pages = 0;
        do {
          const result = await syncPage(next);
          if (!result) break;
          next = result.nextOffset;
          pages += 1;
          if (!result.hasMore || pages >= 5) break;
        } while (!stopped);
      } catch (error) {
        if (!stopped) {
          setStreamState("UNAVAILABLE");
          setFeedError(error instanceof Error ? error.message : "Unable to follow ledger activity");
        }
      }
    };

    void sync();
    const timer = window.setInterval(() => { void sync(); }, 10000);
    return () => {
      stopped = true;
      window.clearInterval(timer);
    };
  }, [profile, networkId, connected]);

  useEffect(() => {
    if (!initialFocusId || detail || !data) return;
    const sources: Array<[string, JsonObject[]]> = [
      ["node", nodes], ["peer", peers], ["participant", participants],
      ["space", spaces], ["region", regions], ["wallet", wallets],
      ["token", tokens], ["contract", contracts], ["loan", loans],
      ["program", programs], ["event", list(data, "events")],
    ];
    for (const [kind, records] of sources) {
      const match = records.find((record) => getId(record) === initialFocusId);
      if (match) {
        setDetail({ kind, value: match });
        return;
      }
    }
  }, [initialFocusId, data, detail, nodes, peers, participants, spaces, regions, wallets, tokens, contracts, loans, programs]);
  
  const allEvents = useMemo(() => {
    const initial = list(data, "events");
    const combined = [...initial, ...events];
    const seen = new Set<string>();
    return combined.filter((event) => {
      const key = text(event.event_hash ?? event.event_id ?? event.id ?? JSON.stringify(event));
      if (seen.has(key)) return false;
      seen.add(key);
      return true;
    }).reverse();
  }, [data, events]);

  async function refreshNetwork() {
    setRefreshing(true);
    try {
      const response = await fetch("/api/explorer?network=" + profile.toLowerCase(), { cache: "no-store" });
      const payload = await response.json() as Snapshot;
      setSnapshot(payload);
    } catch (error) {
      setSnapshot({ ...snapshot, reachable: false, data: null,
        error: error instanceof Error ? error.message : "Network refresh failed" });
    } finally {
      setRefreshing(false);
    }
  }

  async function loadOlderEvents() {
    const firstOffset = firstEventOffset.current;
    if (!connected || firstOffset === null || firstOffset <= 0 || loadingOlderEvents) return;
    const offset = Math.max(firstOffset - 100, 0);
    setLoadingOlderEvents(true);
    try {
      const url = new URL("/api/events", window.location.origin);
      url.searchParams.set("network", profile.toLowerCase());
      url.searchParams.set("limit", "100");
      url.searchParams.set("offset", String(offset));
      const response = await fetch(url.toString(), { cache: "no-store" });
      const payload = await response.json() as JsonObject;
      if (!response.ok || !Array.isArray(payload.events)) {
        throw new Error(text(payload.error, "Older ledger events are unavailable"));
      }
      if (payload.network_id !== networkId) {
        throw new Error("The event page did not prove the selected network identity; it was not added.");
      }
      const older = (payload.events as unknown[]).filter((value): value is JsonObject =>
        value !== null && typeof value === "object" && !Array.isArray(value)
      );
      setEvents((current) => {
        const combined = [...older, ...current];
        const seen = new Set<string>();
        return combined.filter((event) => {
          const key = text(event.event_hash ?? event.event_id ??
            event.id ?? event.sequence ?? JSON.stringify(event));
          if (seen.has(key)) return false;
          seen.add(key);
          return true;
        });
      });
      const pageOffset = asNumber(payload.offset) ?? offset;
      firstEventOffset.current = pageOffset;
      setHasOlderEvents(pageOffset > 0);
      setFeedError("");
    } catch (error) {
      setFeedError(error instanceof Error ? error.message : "Unable to load older ledger events");
    } finally {
      setLoadingOlderEvents(false);
    }
  }

  async function runReplay() {
    setVerifying(true);
    try {
      const response = await fetch("/api/replay?network=" + profile.toLowerCase(), { cache: "no-store" });
      const payload = await response.json() as JsonObject;
      setVerification(payload);
    } catch (error) {
      setVerification({ verification_status: "UNAVAILABLE",
        error: error instanceof Error ? error.message : "Replay verification unavailable" });
    } finally {
      setVerifying(false);
    }
  }

  async function runReconstruction() {
    if (!detail || !["space", "region", "wallet", "token", "contract", "loan"].includes(detail.kind)) return;
    const kind = text(detail.value.entity_kind ?? detail.kind).toLowerCase();
    const id = getId(detail.value);
    setVerifying(true);
    try {
      const url = new URL("/api/reconstruction", window.location.origin);
      url.searchParams.set("network", profile.toLowerCase());
      url.searchParams.set("entity_kind", kind);
      url.searchParams.set("entity_id", id);
      const response = await fetch(url.toString(), { cache: "no-store" });
      setVerification(await response.json() as JsonObject);
      setSection("verification");
    } catch (error) {
      setVerification({ verification_status: "UNAVAILABLE",
        error: error instanceof Error ? error.message : "Reconstruction unavailable" });
    } finally {
      setVerifying(false);
    }
  }

  function navigate(next: Section) {
    setSection(next);
    const url = new URL(window.location.href);
    url.searchParams.set("tab", next);
    url.searchParams.set("network", profile.toLowerCase());
    url.searchParams.delete("id");
    window.history.replaceState({}, "", url.toString());
    setDetail(null);
  }

  function chooseProfile(next: NetworkProfile) {
    setProfile(next);
    window.location.href = "/?network=" + next.toLowerCase();
  }

  function selectSearchResult(hit: { id: string; title: string; subtitle: string; category: string }) {
    const category = hit.category;
    const nextSection: Section =
      ["space", "region", "wallet"].includes(category) ? "structure" :
      ["token", "contract", "loan", "deeco"].includes(category) ? "economy" :
      ["node", "peer", "participant", "signer"].includes(category) ? "infrastructure" :
      ["program", "event", "certificate", "transaction"].includes(category) ? "ledger" :
      category === "person" || category === "entity" || category === "agent" ? "web4" : "overview";
    setSection(nextSection);
    setQuery("");
    const value = { id: hit.id, name: hit.title, title: hit.title, category, subtitle: hit.subtitle };
    setDetail({ kind: category, value });
    const url = new URL(window.location.href);
    url.searchParams.set("tab", nextSection);
    url.searchParams.set("network", profile.toLowerCase());
    url.searchParams.set("id", hit.id);
    window.history.replaceState({}, "", url.toString());
  }

  function selectRecord(kind: string, value: JsonObject) {
    setDetail({ kind, value });
    const url = new URL(window.location.href);
    url.searchParams.set("id", getId(value));
    window.history.replaceState({}, "", url.toString());
  }

  const selectedProfile = profile === "LIVE" ? "Live network" : "Beta network";

  return (
    <main className="min-h-screen bg-[#f5f7fb] text-slate-900">
      <header className="sticky top-0 z-30 border-b border-slate-200/80 bg-white/95 backdrop-blur-xl">
        <div className="mx-auto flex max-w-[1440px] items-center justify-between gap-4 px-4 py-3 sm:px-6 lg:px-8">
          <a href="/" className="flex min-w-0 items-center gap-3">
            <div className="grid h-9 w-9 shrink-0 place-items-center rounded-xl bg-slate-950 text-sm font-bold text-white">E</div>
            <div className="min-w-0">
              <div className="text-[13px] font-bold tracking-[0.12em] text-slate-950">EVECHAIN</div>
              <div className="text-[10px] font-medium tracking-[0.16em] text-slate-400">PUBLIC NETWORK EXPLORER</div>
            </div>
          </a>
          <div className="flex items-center gap-2">
            <div className="hidden items-center gap-1 rounded-xl border border-slate-200 bg-slate-50 p-1 sm:flex">
              {(["BETA", "LIVE"] as NetworkProfile[]).map((item) => (
                <button key={item} type="button" onClick={() => chooseProfile(item)}
                  aria-pressed={profile === item}
                  className={"rounded-lg px-3 py-1.5 text-[11px] font-semibold transition " +
                    (profile === item ? "bg-white text-slate-950 shadow-sm" : "text-slate-500 hover:text-slate-900")}>
                  {item}
                </button>
              ))}
            </div>
            <span className={"inline-flex items-center gap-2 rounded-full border px-3 py-1.5 text-[10px] font-semibold " +
              (connected ? "border-emerald-200 bg-emerald-50 text-emerald-700" :
                "border-amber-200 bg-amber-50 text-amber-800")}>
              <span className={"h-1.5 w-1.5 rounded-full " + (connected ? "bg-emerald-500" : "bg-amber-500")} />
              {connected ? "NETWORK CONNECTED" : "NETWORK UNAVAILABLE"}
            </span>
            <button type="button" aria-label="Refresh network snapshot" onClick={() => void refreshNetwork()}
              disabled={refreshing}
              className="grid h-9 w-9 place-items-center rounded-xl border border-slate-200 text-slate-500 transition hover:bg-slate-50 disabled:opacity-50">
              <RefreshCw className={"h-4 w-4 " + (refreshing ? "animate-spin" : "")} />
            </button>
          </div>
        </div>
        <div className="border-t border-slate-100 sm:hidden">
          <div className="mx-auto flex max-w-[1440px] gap-2 px-4 py-2">
            {(["BETA", "LIVE"] as NetworkProfile[]).map((item) => (
              <button key={item} type="button" onClick={() => chooseProfile(item)}
                className={"rounded-lg border px-3 py-1.5 text-[10px] font-semibold " +
                  (profile === item ? "border-slate-900 bg-slate-900 text-white" : "border-slate-200 bg-white text-slate-500")}>
                {item}
              </button>
            ))}
          </div>
        </div>
      </header>

      <div className="mx-auto grid max-w-[1440px] gap-6 px-4 py-6 sm:px-6 lg:grid-cols-[220px_minmax(0,1fr)] lg:px-8 lg:py-8">
        <aside className="lg:sticky lg:top-[88px] lg:h-[calc(100vh-112px)]">
          <div className="mb-3 hidden px-3 text-[10px] font-bold uppercase tracking-[0.18em] text-slate-400 lg:block">Explorer</div>
          <nav className="flex gap-1 overflow-x-auto rounded-2xl border border-slate-200 bg-white p-2 lg:flex-col lg:overflow-visible">
            {SECTIONS.map(({ id, label, icon: Icon }) => (
              <button key={id} type="button" onClick={() => navigate(id)}
                className={"flex shrink-0 items-center gap-3 rounded-xl px-3 py-2.5 text-left text-xs font-semibold transition " +
                  (section === id ? "bg-slate-950 text-white" : "text-slate-500 hover:bg-slate-100 hover:text-slate-900")}>
                <Icon className="h-4 w-4" />
                {label}
              </button>
            ))}
          </nav>
          <div className="mt-5 hidden rounded-2xl border border-slate-200 bg-white p-4 lg:block">
            <div className="flex items-center gap-2 text-xs font-semibold text-slate-800"><Compass className="h-4 w-4 text-slate-400" />Independent observer</div>
            <p className="mt-2 text-[11px] leading-5 text-slate-500">
              This explorer reads public network state. It does not hold participant keys, submit operations, or administer nodes.
            </p>
          </div>
        </aside>

        <div className="min-w-0 space-y-6">
          <div className="flex flex-col justify-between gap-4 md:flex-row md:items-end">
            <div>
              <div className="mb-2 flex flex-wrap items-center gap-2 text-[10px] font-semibold uppercase tracking-[0.15em] text-slate-400">
                <span>{selectedProfile}</span><span className="text-slate-300">/</span><span>Read-only network data</span>
              </div>
              <h1 className="text-2xl font-semibold tracking-tight text-slate-950 sm:text-3xl">
                {section === "overview" ? "Observe the network." : SECTIONS.find((item) => item.id === section)?.label}
              </h1>
              <p className="mt-2 max-w-2xl text-sm leading-6 text-slate-500">
                {section === "overview" ? "A public view of Evechain’s canonical state, infrastructure and committed activity." :
                  "Inspect public records and protocol evidence from the selected Evechain network."}
              </p>
            </div>
            <div className="relative w-full md:max-w-[340px]">
              <Search className="pointer-events-none absolute left-3 top-3 h-4 w-4 text-slate-400" />
              <input value={query} onChange={(event) => setQuery(event.target.value)}
                placeholder={connected ? "Search public network records…" : "Select a connected network to search"}
                className="h-10 w-full rounded-xl border border-slate-200 bg-white pl-9 pr-9 text-xs outline-none transition placeholder:text-slate-400 focus:border-slate-400 focus:ring-2 focus:ring-slate-100 disabled:cursor-not-allowed disabled:bg-slate-50" disabled={!connected} />
              {query ? <button type="button" aria-label="Clear search" onClick={() => setQuery("")}
                className="absolute right-3 top-3 text-slate-400 hover:text-slate-700"><X className="h-4 w-4" /></button> : null}
            </div>
          </div>

          {connected ? (
            <div className="rounded-2xl border border-slate-200 bg-white px-4 py-3">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="flex items-center gap-2 text-xs font-semibold text-slate-800">
                  <ShieldCheck className="h-4 w-4 text-emerald-600" />
                  Network identity verified against the signed manifest
                </div>
                <span className="font-mono text-[10px] text-slate-500">
                  {typeof snapshot.healthy_providers === "number" ? snapshot.healthy_providers + " healthy RPCs" : "RPC provider verified"}
                  {typeof snapshot.independent_operators === "number" ? " · " + snapshot.independent_operators + " operators" : ""}
                </span>
              </div>
              <p className="mt-1 text-[11px] leading-5 text-slate-500">
                {snapshot.provider_behind
                  ? "This provider is behind the highest observed provider height. Its reported state is not promoted over the other providers."
                  : "Provider source: " + text(snapshot.endpoint) + (typeof snapshot.provider_height === "number" ? " · height " + snapshot.provider_height.toLocaleString() : "")}
                {" "}Consensus finality is not independently verified by this Explorer yet; displayed identity verification is not a finality proof.
              </p>
              {snapshot.manifest_hash ? (
                <p className="mt-1 truncate font-mono text-[9px] text-slate-400">Manifest {snapshot.manifest_hash}</p>
              ) : null}
            </div>
          ) : null}

          {!connected ? (
            <div className="rounded-2xl border border-amber-200 bg-amber-50 p-5">
              <div className="flex items-start gap-3">
                <CircleAlert className="mt-0.5 h-5 w-5 shrink-0 text-amber-700" />
                <div>
                  <h2 className="text-sm font-semibold text-amber-950">
                    {snapshot.configured === false ? "This network endpoint is not configured" : "The selected network cannot be verified"}
                  </h2>
                  <p className="mt-1 text-xs leading-6 text-amber-900/80">
                    {snapshot.error || "A matching network profile and identity could not be confirmed. Network records are withheld rather than shown as empty or substituted from another profile."}
                  </p>
                  <p className="mt-2 text-[10px] font-mono text-amber-800">
                    Requested profile: {profile} · Endpoint: {snapshot.endpoint || "not configured"}
                  </p>
                </div>
              </div>
            </div>
          ) : null}

          {query.trim() && connected ? (
            <section className="overflow-hidden rounded-2xl border border-slate-200 bg-white">
              <div className="border-b border-slate-100 px-5 py-4">
                <div className="flex items-center justify-between gap-3">
                  <h2 className="text-sm font-semibold">Global network search</h2>
                  {searchLoading ? <span className="text-[10px] text-slate-400">Searching…</span> :
                    <span className="font-mono text-[10px] text-slate-400">{displayedSearchResults.length.toLocaleString()} results</span>}
                </div>
                <p className="mt-1 text-xs text-slate-500">Searches public records and identifier lookups on the selected network</p>
              </div>
              {displayedSearchResults.length ? displayedSearchResults.map((item, index) => (
                <button key={item.id + ":" + index} type="button" onClick={() => selectSearchResult(item)}
                  className="flex w-full items-center justify-between border-b border-slate-100 px-5 py-3 text-left hover:bg-slate-50">
                  <div className="min-w-0">
                    <div className="flex items-center gap-2">
                      <span className="truncate text-xs font-semibold">{item.title}</span>
                      <span className="shrink-0 rounded bg-slate-100 px-1.5 py-0.5 text-[9px] font-semibold uppercase text-slate-500">{item.category}</span>
                      {item.exact ? <span className="shrink-0 text-[9px] font-semibold text-emerald-700">EXACT</span> : null}
                    </div>
                    <div className="mt-1 truncate font-mono text-[10px] text-slate-400">{item.subtitle || item.id}</div>
                  </div>
                  <ChevronRight className="h-4 w-4 text-slate-300" />
                </button>
              )) : (
                <div className="px-5 py-8 text-center text-xs text-slate-500">
                  {searchLoading ? "Searching the selected network…" : searchHint || "No matching records were returned."}
                </div>
              )}
              {searchHint && displayedSearchResults.length > 0 ?
                <p className="border-t border-slate-100 px-5 py-3 text-[10px] text-slate-400">{searchHint}</p> : null}
            </section>
          ) : null}

          {!query.trim() && connected && section === "overview" ? (
            <>
              <div className="grid gap-3 sm:grid-cols-2 xl:grid-cols-4">
                <Metric label="Block / commit height" value={networkHeight === null ? "—" : countLabel(networkHeight)} note="Reported by the selected node" icon={Blocks} />
                <Metric label="Nodes" value={countLabel(nodes.length)} note="Public node records" icon={Network} />
                <Metric label="Participants" value={countLabel(participants.length)} note="Registered network participants" icon={Globe2} />
                <Metric label="Ledger events" value={countLabel(asNumber(status.event_count) ?? asNumber(info.event_count) ?? allEvents.length)} note="Committed history available to this node" icon={Activity} />
              </div>

              <div className="grid gap-4 xl:grid-cols-[1.25fr_0.75fr]">
                <section className="rounded-2xl border border-slate-200 bg-white p-5">
                  <div className="flex items-center justify-between">
                    <div><div className="text-xs font-semibold text-slate-500">Network identity</div>
                      <div className="mt-2 text-lg font-semibold text-slate-950">{text(info.network_name, profile + " network")}</div></div>
                    <StateTag value={connected ? healthState : "UNAVAILABLE"} />
                  </div>
                  <div className="mt-5 grid gap-4 sm:grid-cols-2">
                    <div><div className="text-[10px] font-semibold uppercase tracking-wider text-slate-400">Network ID</div>
                      <div className="mt-1 break-all font-mono text-xs text-slate-700">{networkId}</div></div>
                    <div><div className="text-[10px] font-semibold uppercase tracking-wider text-slate-400">Protocol version</div>
                      <div className="mt-1 font-mono text-xs text-slate-700">{text(info.protocol_version ?? data?.protocol_version)}</div></div>
                    <div className="sm:col-span-2"><div className="text-[10px] font-semibold uppercase tracking-wider text-slate-400">Genesis commitment</div>
                      <div className="mt-1 break-all font-mono text-[11px] text-slate-600">{genesis}</div></div>
                  </div>
                </section>
                <section className="rounded-2xl border border-slate-200 bg-white p-5">
                  <div className="flex items-center gap-2 text-xs font-semibold text-slate-800"><ShieldCheck className="h-4 w-4 text-slate-400" />Node health & verification</div>
                  <div className="mt-4 space-y-3">
                    <div className="flex items-center justify-between text-xs"><span className="text-slate-500">Node health</span><StateTag value={healthState} /></div>
                    <div className="flex items-center justify-between text-xs"><span className="text-slate-500">Ledger proofs</span><StateTag value={proofs.chain_valid === true ? "VERIFIED" : proofs.chain_valid === false ? "INVALID" : "UNVERIFIED"} /></div>
                    <div className="flex items-center justify-between text-xs"><span className="text-slate-500">Deterministic replay</span><StateTag value={replay.valid === true ? "VERIFIED" : replay.valid === false ? "INVALID" : "UNVERIFIED"} /></div>
                    <div className="flex items-center justify-between text-xs"><span className="text-slate-500">Activity follower</span><StateTag value={streamState} /></div>
                  </div>
                </section>
              </div>
              {feedError ? <p className="rounded-xl border border-amber-200 bg-amber-50 px-4 py-3 text-[11px] leading-5 text-amber-800">{feedError}</p> : null}
              <div className="grid gap-4 xl:grid-cols-[1fr_1fr]">
                <EventList events={allEvents} onSelect={(item) => selectRecord("event", item)} onLoadOlder={() => void loadOlderEvents()} loadingOlder={loadingOlderEvents} hasOlder={hasOlderEvents} />
                <RecordList title="Network infrastructure" description="Nodes and peer connections reported by the selected network" items={[...nodes, ...peers]} empty="No node or peer records were returned by the network snapshot." onSelect={(item) => selectRecord("node", item)} />
              </div>
            </>
          ) : null}

          {!query.trim() && connected && section === "infrastructure" ? (
            <div className="grid gap-4 xl:grid-cols-2">
              <RecordList title="Nodes" description="Node identities, roles, sync heights and health" items={nodes} empty="The network snapshot does not currently expose node records." onSelect={(item) => selectRecord("node", item)} />
              <RecordList title="Peers" description="Peer connections and synchronization state" items={peers} empty="No peer records are currently available." onSelect={(item) => selectRecord("peer", item)} />
              <RecordList title="Participants" description="Registered participants and their public membership data" items={participants} empty="No participant records are currently available." onSelect={(item) => selectRecord("participant", item)} />
              <section className="rounded-2xl border border-slate-200 bg-white p-5">
                <h2 className="text-sm font-semibold">BFT consensus</h2>
                <p className="mt-1 text-xs text-slate-500">Public consensus state reported by the selected node</p>
                <div className="mt-5 grid grid-cols-2 gap-4">
                  {([
                    ["Current height", consensus.height ?? info.height],
                    ["Epoch", consensus.epoch ?? info.epoch],
                    ["Quorum threshold (bps)", consensus.quorum_threshold_bps],
                    ["Active signers", consensus.active_signer_count ?? consensus.signer_count],
                    ["Committed proposals", consensus.proposals_committed],
                    ["Certificates", certificates.length],
                  ] as Array<[string, unknown]>).map(([label, value]) => (
                    <div key={String(label)} className="rounded-xl bg-slate-50 p-3">
                      <div className="text-[10px] text-slate-500">{label}</div>
                      <div className="mt-1 text-sm font-semibold text-slate-900">{text(value)}</div>
                    </div>
                  ))}
                </div>
                <div className="mt-4 break-all text-[10px] leading-5 text-slate-400">Signer-set hash: {text(consensus.signer_set_hash)}</div>
              </section>
            </div>
          ) : null}

          {!query.trim() && connected && section === "structure" ? (
            <div className="grid gap-4 xl:grid-cols-2">
              <RecordList title="Spaces" description="Canonical network spaces" items={spaces} empty="No space records were returned." onSelect={(item) => selectRecord("space", item)} />
              <RecordList title="Regions" description="Regions and their parent-space relationships" items={regions} empty="No region records were returned." onSelect={(item) => selectRecord("region", item)} />
              <RecordList title="Wallets" description="Public wallet identities and balances" items={wallets} empty="No wallet records were returned." onSelect={(item) => selectRecord("wallet", item)} />
            </div>
          ) : null}

          {!query.trim() && connected && section === "economy" ? (
            <div className="grid gap-4 xl:grid-cols-2">
              <RecordList title="DeEco economies" description="Network-registered decentralized economies and public market configuration" items={deecoEconomies} empty="No DeEco economy records are currently exposed by this network." onSelect={(item) => selectRecord("deeco", item)} />
              <RecordList title="Tokens" description="Token metadata, supply and conservation reports" items={tokens} empty="No token records were returned." onSelect={(item) => selectRecord("token", item)} />
              <RecordList title="Balances" description="Recorded token balances by wallet" items={balances} empty="No balance records were returned." onSelect={(item) => selectRecord("balance", item)} />
              <RecordList title="Contracts" description="Canonical vContract records and execution state" items={contracts} empty="No contract records were returned." onSelect={(item) => selectRecord("contract", item)} />
              <RecordList title="Loans" description="Canonical loan and repayment records" items={loans} empty="No loan records were returned." onSelect={(item) => selectRecord("loan", item)} />
              <div className="rounded-2xl border border-slate-200 bg-white p-5 xl:col-span-2">
                <h2 className="text-sm font-semibold">Projection & settlement</h2>
                <p className="mt-2 text-xs leading-6 text-slate-500">
                  Projection and reconstruction are shown only when their state and commitments are exposed by the authoritative network API. The current public snapshot does not expose canonical projection records, so no projection activity is inferred from legacy library data.
                </p>
              </div>
            </div>
          ) : null}

          {!query.trim() && connected && section === "web4" ? (
            <div className="space-y-4">
              <section className="rounded-2xl border border-slate-200 bg-white p-5">
                <div className="flex items-center justify-between gap-3">
                  <div><h2 className="text-sm font-semibold">Web4 protocol surface</h2>
                    <p className="mt-1 text-xs text-slate-500">The network-reported Web4 runtime flag</p></div>
                  <StateTag value={info.web4_enabled === true ? "ENABLED" : info.web4_enabled === false ? "DISABLED" : "UNKNOWN"} />
                </div>
              </section>
              {web4Summary && web4Summary.counts ? (
                <section className="rounded-2xl border border-slate-200 bg-white p-5">
                  <h3 className="text-xs font-semibold text-slate-800">Public Web4 network summary</h3>
                  <p className="mt-1 text-[11px] text-slate-500">Aggregate counts returned by the network’s public Web4 summary endpoint</p>
                  <div className="mt-4 grid grid-cols-2 gap-3 sm:grid-cols-5">
                    {([
                      ["Persons", object(web4Summary.counts).persons],
                      ["Entities", object(web4Summary.counts).entities],
                      ["Agents", object(web4Summary.counts).agents],
                      ["Assignments", object(web4Summary.counts).assignments],
                      ["Capability grants", object(web4Summary.counts).capability_grants],
                    ] as Array<[string, unknown]>).map(([label, value]) => (
                      <div key={String(label)} className="rounded-xl bg-slate-50 p-3">
                        <div className="text-[10px] text-slate-500">{label}</div>
                        <div className="mt-1 text-lg font-semibold text-slate-900">{countLabel(value)}</div>
                      </div>
                    ))}
                  </div>
                </section>
              ) : null}
              <div className="grid gap-4 xl:grid-cols-3">
                <RecordList title="Entities" description="Public Entity records" items={web4Entities} empty="Detailed Entity records are not currently included in the public explorer snapshot." onSelect={(item) => selectRecord("entity", item)} />
                <RecordList title="Agents" description="Agent assignments and public agent records" items={web4Agents} empty="Detailed Agent records are not currently included in the public explorer snapshot." onSelect={(item) => selectRecord("agent", item)} />
                <RecordList title="Capability grants" description="Public authorization records" items={capabilityGrants} empty="Capability grant records are not currently included in the public explorer snapshot." onSelect={(item) => selectRecord("capability_grant", item)} />
              </div>
              <p className="text-[11px] leading-5 text-slate-400">
                An enabled protocol flag is not evidence that Entity, Agent or grant records are individually indexed. Missing API coverage is reported explicitly.
              </p>
            </div>
          ) : null}

          {!query.trim() && connected && section === "ledger" ? (
            <div className="space-y-4">
              <EventList events={allEvents} onSelect={(item) => selectRecord("event", item)} />
              <div className="grid gap-4 xl:grid-cols-2">
                <RecordList title="Programs" description="Submitted program records and committed outputs" items={programs} empty="No program records were returned." onSelect={(item) => selectRecord("program", item)} />
                <RecordList title="Consensus certificates" description="Finality and quorum evidence" items={certificates} empty="No certificates were returned." onSelect={(item) => selectRecord("certificate", item)} />
              </div>
            </div>
          ) : null}

          {!query.trim() && connected && section === "verification" ? (
            <div className="space-y-4">
              <section className="rounded-2xl border border-slate-200 bg-white p-5">
                <div className="flex flex-wrap items-center justify-between gap-3">
                  <div><h2 className="text-sm font-semibold">Ledger integrity</h2>
                    <p className="mt-1 text-xs text-slate-500">Inspect node-reported proofs, replay and state commitments</p></div>
                  <button type="button" onClick={() => void runReplay()} disabled={!connected || verifying}
                    className="inline-flex items-center gap-2 rounded-xl bg-slate-950 px-3.5 py-2.5 text-xs font-semibold text-white transition hover:bg-slate-800 disabled:cursor-not-allowed disabled:opacity-40">
                    <ShieldCheck className="h-4 w-4" />{verifying ? "Verifying…" : "Run deterministic replay"}
                  </button>
                </div>
                <div className="mt-5 grid gap-3 sm:grid-cols-2">
                  <div className="rounded-xl bg-slate-50 p-4"><div className="text-[10px] font-semibold uppercase tracking-wider text-slate-400">State root</div>
                    <div className="mt-2 break-all font-mono text-[11px] text-slate-700">{stateRoot}</div></div>
                  <div className="rounded-xl bg-slate-50 p-4"><div className="text-[10px] font-semibold uppercase tracking-wider text-slate-400">Event history root</div>
                    <div className="mt-2 break-all font-mono text-[11px] text-slate-700">{eventRoot}</div></div>
                </div>
                <div className="mt-4 grid gap-3 sm:grid-cols-3">
                  <div className="rounded-xl border border-slate-100 p-3"><div className="text-[10px] text-slate-500">Proof chain</div><div className="mt-2"><StateTag value={proofs.chain_valid === true ? "VERIFIED" : proofs.chain_valid === false ? "INVALID" : "UNVERIFIED"} /></div></div>
                  <div className="rounded-xl border border-slate-100 p-3"><div className="text-[10px] text-slate-500">Replay</div><div className="mt-2"><StateTag value={replay.valid === true ? "VERIFIED" : replay.valid === false ? "INVALID" : "UNVERIFIED"} /></div></div>
                  <div className="rounded-xl border border-slate-100 p-3"><div className="text-[10px] text-slate-500">Storage health</div><div className="mt-2"><StateTag value={health.storage_ok === true ? "HEALTHY" : health.storage_ok === false ? "UNHEALTHY" : "UNKNOWN"} /></div></div>
                </div>
              </section>
              {verification ? (
                <section className="rounded-2xl border border-slate-200 bg-white p-5">
                  <div className="flex items-center justify-between gap-3">
                    <h2 className="text-sm font-semibold">Verification result</h2>
                    <StateTag value={text(verification.verification_status ?? (verification.verified === true ? "VERIFIED" : verification.verified === false ? "INVALID" : "UNAVAILABLE"))} />
                  </div>
                  <pre className="mt-4 max-h-[420px] overflow-auto rounded-xl bg-slate-950 p-4 text-[10px] leading-5 text-slate-200">{JSON.stringify(verification, null, 2)}</pre>
                </section>
              ) : null}
              {detail && ["space", "region", "wallet", "token", "contract", "loan"].includes(detail.kind) ? (
                <section className="rounded-2xl border border-slate-200 bg-white p-5">
                  <div className="flex flex-wrap items-center justify-between gap-3">
                    <div><h2 className="text-sm font-semibold">Reconstruct selected record</h2>
                      <p className="mt-1 font-mono text-[10px] text-slate-400">{detail.kind} · {getId(detail.value)}</p></div>
                    <button type="button" onClick={() => void runReconstruction()} disabled={!connected || verifying}
                      className="rounded-xl border border-slate-300 px-3.5 py-2 text-xs font-semibold text-slate-700 hover:bg-slate-50 disabled:opacity-40">
                      {verifying ? "Verifying…" : "Verify reconstruction"}
                    </button>
                  </div>
                </section>
              ) : null}
            </div>
          ) : null}

          {detail ? (
            <section className="rounded-2xl border border-slate-300 bg-white p-5 shadow-sm">
              <div className="flex items-center justify-between gap-3">
                <div><div className="text-[10px] font-semibold uppercase tracking-wider text-slate-400">Selected public record · {detail.kind}</div>
                  <h2 className="mt-1 text-sm font-semibold">{primary(detail.value)}</h2></div>
                <button type="button" aria-label="Close record details" onClick={() => setDetail(null)}
                  className="rounded-lg p-2 text-slate-400 hover:bg-slate-100 hover:text-slate-700"><X className="h-4 w-4" /></button>
              </div>
              <pre className="mt-4 max-h-[360px] overflow-auto rounded-xl bg-slate-950 p-4 text-[10px] leading-5 text-slate-200">{JSON.stringify(detail.value, null, 2)}</pre>
              {section !== "verification" ? <button type="button" onClick={() => navigate("verification")}
                className="mt-3 inline-flex items-center gap-2 text-xs font-semibold text-slate-700 hover:text-slate-950">
                Inspect verification <ArrowUpRight className="h-3.5 w-3.5" />
              </button> : null}
            </section>
          ) : null}

          <footer className="flex flex-col justify-between gap-2 border-t border-slate-200 py-5 text-[10px] text-slate-400 sm:flex-row sm:items-center">
            <span>Evechain Explorer · Public, read-only network observer</span>
            <span className="font-mono">Profile {profile} · {connected ? "Identity verified · finality unverified" : "Identity unavailable"}</span>
          </footer>
        </div>
      </div>
    </main>
  );
}
