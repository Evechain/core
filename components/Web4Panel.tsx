"use client";

import { useCallback, useEffect, useState } from "react";

type Web4Summary = {
  network_id: string;
  web4_enabled: boolean;
  counts: {
    persons: number;
    entities: number;
    agents: number;
    assignments: number;
    capability_grants: number;
  };
  entities: Array<{ entity_id: string; entity_type: string; status: string; version: number }>;
  agents: Array<{ agent_id: string; status: string; controller: { kind: string; id: string }; key_version: number }>;
};

type SignedEntityRead = {
  entity?: { entity_id: string; name: string; entity_type: string; status: string; owner: unknown; controller: unknown; version: number };
  assignments?: Array<{ assignment_id: string; entity_id: string; agent_id: string; status: string; capability_grant_ids: string[]; expires_at_ms?: number | null }>;
  agents?: Array<{ agent: { agent_id: string; status: string; key_version: number }; assignment: { assignment_id: string; status: string } }>;
  capabilities?: Array<{ grant_id: string; subject: unknown; rights: string[]; effect: string; scope: unknown; revoked_at_ms?: number | null }>;
};

export function Web4Panel() {
  const [summary, setSummary] = useState<Web4Summary | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [entityId, setEntityId] = useState("");
  const [actorPubkey, setActorPubkey] = useState("");
  const [timestamp, setTimestamp] = useState(() => Date.now().toString());
  const [signature, setSignature] = useState("");
  const [reading, setReading] = useState(false);
  const [readError, setReadError] = useState<string | null>(null);
  const [entityRead, setEntityRead] = useState<SignedEntityRead | null>(null);

  const refresh = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      const response = await fetch("/api/web4/summary", { cache: "no-store" });
      const data = (await response.json()) as Web4Summary & { error?: string };
      if (!response.ok) throw new Error(data.error ?? `Web4 API returned HTTP ${response.status}`);
      setSummary(data);
    } catch (cause) {
      setSummary(null);
      setError(cause instanceof Error ? cause.message : String(cause));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  async function readEntity(event: React.FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setReading(true);
    setReadError(null);
    setEntityRead(null);
    try {
      if (!summary?.web4_enabled) throw new Error("Web4 is not enabled on this network.");
      const response = await fetch(`/api/web4/read/entities/${encodeURIComponent(entityId.trim())}`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          network_id: summary.network_id,
          actor_pubkey: actorPubkey.trim(),
          timestamp_ms: Number(timestamp),
          signature: signature.trim(),
        }),
      });
      const data = (await response.json()) as SignedEntityRead & { error?: string };
      if (!response.ok) throw new Error(data.error ?? `Signed READ returned HTTP ${response.status}`);
      setEntityRead(data);
    } catch (cause) {
      setReadError(cause instanceof Error ? cause.message : String(cause));
    } finally {
      setReading(false);
    }
  }

  return (
    <section className="space-y-5">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div>
          <div className="text-xs font-semibold uppercase tracking-[0.16em] text-slate-500">Web4 protocol</div>
          <h2 className="mt-1 text-xl font-semibold text-slate-950">Principals, entities and agents</h2>
          <p className="mt-1 max-w-3xl text-sm text-slate-600">
            Live registry data from the authoritative Rust node. Detailed entity records are returned only after a signed, entity-scoped READ authorization.
          </p>
        </div>
        <button
          type="button"
          onClick={() => void refresh()}
          disabled={loading}
          className="border border-slate-300 bg-white px-3 py-2 text-xs font-medium text-slate-700 hover:bg-slate-50 disabled:opacity-50"
        >
          {loading ? "Refreshing…" : "Refresh registry"}
        </button>
      </div>

      {error && (
        <div role="alert" className="border border-amber-200 bg-amber-50 p-3 text-sm text-amber-900">
          Web4 registry unavailable: {error}
        </div>
      )}

      {summary && (
        <>
          <div className="flex flex-wrap items-center gap-2 text-xs">
            <span className="font-mono text-slate-500">{summary.network_id}</span>
            <span className={summary.web4_enabled ? "border border-emerald-200 bg-emerald-50 px-2 py-1 text-emerald-800" : "border border-amber-200 bg-amber-50 px-2 py-1 text-amber-900"}>
              {summary.web4_enabled ? "WEB4 ENABLED" : "WEB4 DISABLED"}
            </span>
          </div>
          <div className="grid grid-cols-2 gap-3 md:grid-cols-5">
            {Object.entries(summary.counts).map(([label, count]) => (
              <div key={label} className="border border-slate-200 bg-white p-3">
                <div className="text-[10px] uppercase tracking-wide text-slate-500">{label.replaceAll("_", " ")}</div>
                <div className="mt-1 font-mono text-2xl font-semibold text-slate-950">{count}</div>
              </div>
            ))}
          </div>

          <div className="grid gap-4 lg:grid-cols-2">
            <div className="border border-slate-200 bg-white">
              <div className="border-b border-slate-200 px-4 py-3">
                <h3 className="text-sm font-semibold text-slate-900">Entity registry</h3>
                <p className="mt-1 text-xs text-slate-500">Identifiers and lifecycle status only; detailed records require READ.</p>
              </div>
              <div className="divide-y divide-slate-100">
                {summary.entities.length === 0 && <p className="p-4 text-sm text-slate-500">No entities are registered.</p>}
                {summary.entities.map((entity) => (
                  <button
                    type="button"
                    key={entity.entity_id}
                    onClick={() => setEntityId(entity.entity_id)}
                    className="flex w-full items-center justify-between gap-3 px-4 py-3 text-left hover:bg-slate-50"
                  >
                    <span className="min-w-0">
                      <span className="block truncate font-mono text-xs text-slate-900">{entity.entity_id}</span>
                      <span className="mt-1 block text-[11px] text-slate-500">{entity.entity_type} · v{entity.version}</span>
                    </span>
                    <span className="shrink-0 text-[10px] font-medium text-slate-600">{entity.status}</span>
                  </button>
                ))}
              </div>
            </div>
            <div className="border border-slate-200 bg-white">
              <div className="border-b border-slate-200 px-4 py-3">
                <h3 className="text-sm font-semibold text-slate-900">Agent registry</h3>
                <p className="mt-1 text-xs text-slate-500">Public identity and controller references; no private key material is returned.</p>
              </div>
              <div className="divide-y divide-slate-100">
                {summary.agents.length === 0 && <p className="p-4 text-sm text-slate-500">No agents are registered.</p>}
                {summary.agents.map((agent) => (
                  <div key={agent.agent_id} className="px-4 py-3">
                    <div className="font-mono text-xs text-slate-900">{agent.agent_id}</div>
                    <div className="mt-1 text-[11px] text-slate-500">
                      {agent.status} · key v{agent.key_version} · {agent.controller.kind.toLowerCase()} {agent.controller.id}
                    </div>
                  </div>
                ))}
              </div>
            </div>
          </div>

          <div className="border border-slate-200 bg-white p-4">
            <h3 className="text-sm font-semibold text-slate-900">Read an entity with a signed request</h3>
            <p className="mt-1 text-xs leading-5 text-slate-600">
              Sign the canonical payload for domain <code>vnetwork/web4/read/v1</code>, using the network ID, actor public key, exact ENTITY scope and timestamp below. The server verifies the signature and checks READ against committed capability state.
            </p>
            <form onSubmit={readEntity} className="mt-4 grid gap-3 md:grid-cols-2">
              <label className="space-y-1 text-xs text-slate-700">
                <span>Entity ID</span>
                <input required value={entityId} onChange={(event) => setEntityId(event.target.value)} className="w-full border border-slate-300 px-3 py-2 font-mono text-xs" placeholder="ent_…" />
              </label>
              <label className="space-y-1 text-xs text-slate-700">
                <span>Actor public key (hex)</span>
                <input required value={actorPubkey} onChange={(event) => setActorPubkey(event.target.value)} className="w-full border border-slate-300 px-3 py-2 font-mono text-xs" placeholder="64 hexadecimal characters" />
              </label>
              <label className="space-y-1 text-xs text-slate-700">
                <span>Timestamp (milliseconds)</span>
                <input required inputMode="numeric" value={timestamp} onChange={(event) => setTimestamp(event.target.value)} className="w-full border border-slate-300 px-3 py-2 font-mono text-xs" />
              </label>
              <label className="space-y-1 text-xs text-slate-700 md:col-span-2">
                <span>Ed25519 signature (hex)</span>
                <textarea required rows={2} value={signature} onChange={(event) => setSignature(event.target.value)} className="w-full border border-slate-300 px-3 py-2 font-mono text-xs" placeholder="Signature over canonical READ request bytes" />
              </label>
              <div className="flex flex-wrap items-center gap-3 md:col-span-2">
                <button type="submit" disabled={reading || !summary.web4_enabled} className="bg-slate-900 px-4 py-2 text-xs font-medium text-white disabled:opacity-50">
                  {reading ? "Verifying…" : "Verify READ and inspect"}
                </button>
                <button type="button" onClick={() => setTimestamp(Date.now().toString())} className="border border-slate-300 px-3 py-2 text-xs text-slate-700">Use current timestamp</button>
                {!summary.web4_enabled && <span className="text-xs text-amber-800">Enable Web4 through a coordinated network upgrade before using this view.</span>}
              </div>
            </form>
            {readError && <p role="alert" className="mt-3 text-xs text-red-700">{readError}</p>}
            {entityRead && (
              <pre className="mt-4 max-h-96 overflow-auto bg-slate-950 p-4 text-[11px] leading-5 text-emerald-100">
                {JSON.stringify(entityRead, null, 2)}
              </pre>
            )}
          </div>
        </>
      )}
    </section>
  );
}
