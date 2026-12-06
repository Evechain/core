"use client";

import { useCallback, useEffect, useState, type FormEvent } from "react";
import { KeyRound, Lock, RefreshCw, ShieldCheck, UserCheck } from "lucide-react";
import { shortenHash } from "@/lib/format";
import {
  signTransactionEnvelopeClient,
  signWeb4ReadRequestClient,
} from "@/lib/client-crypto";
import { HashChip, VerificationTag } from "./StatusBadge";
import type { BrowserSignerKey } from "@/lib/types";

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
};

type SignedWeb4ReadPayload = {
  person?: {
    person_id: string;
    participant_id: string;
    display_name: string;
    personal_entity_id: string;
    personal_agent_id: string;
    created_at_ms: number;
  };
  entity?: {
    entity_id: string;
    name: string;
    entity_type: string;
    status: string;
    owner: { kind: string; id: string };
    controller: { kind: string; id: string };
    version: number;
  };
  assignments?: Array<{
    assignment_id: string;
    entity_id: string;
    agent_id: string;
    status: string;
    capability_grant_ids: string[];
    expires_at_ms?: number | null;
  }>;
  agents?: Array<{
    agent: { agent_id: string; status: string; key_version: number; public_key_hex?: string | null };
    assignment: { assignment_id: string; status: string };
  }>;
  agent?: { agent_id: string; status: string; key_version: number; public_key_hex?: string | null };
  assignment?: { assignment_id: string; status: string; capability_grant_ids?: string[] };
  capabilities?: Array<{
    grant_id: string;
    subject: { kind: string; id: string };
    rights: string[];
    effect: string;
    scope: { resource_kind: string; resource_id: string };
    revoked_at_ms?: number | null;
  }>;
};

interface Web4PanelProps {
  networkId?: string;
  signerKeys?: Record<string, BrowserSignerKey>;
  activeSignerId?: string | null;
  focusId?: string | null;
  onOpenWallets?: () => void;
  onRefresh?: () => Promise<void>;
  onNotify?: (kind: "success" | "error", msg: string) => void;
}

type Web4OpMode = "CreateEntity" | "RegisterAgent" | "AssignAgent" | "GrantCapability" | "RevokeCapability";

export function Web4Panel({
  networkId,
  signerKeys = {},
  activeSignerId = null,
  focusId,
  onOpenWallets,
  onRefresh,
  onNotify,
}: Web4PanelProps) {
  const [summary, setSummary] = useState<Web4Summary | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  // Signed READ state
  const [readMode, setReadMode] = useState<"entity" | "person">("entity");
  const [targetId, setTargetId] = useState("");
  const [scopeEntityId, setScopeEntityId] = useState("");
  const [actorPubkey, setActorPubkey] = useState("");
  const [timestamp, setTimestamp] = useState(() => Date.now().toString());
  const [signature, setSignature] = useState("");
  const [reading, setReading] = useState(false);
  const [readError, setReadError] = useState<string | null>(null);
  const [readData, setReadData] = useState<SignedWeb4ReadPayload | null>(null);

  // Signed Web4 Operation Console state
  const [opMode, setOpMode] = useState<Web4OpMode>("CreateEntity");
  const [opEntityId, setOpEntityId] = useState(() => `ent_${Date.now()}`);
  const [opEntityName, setOpEntityName] = useState("");
  const [opEntityType, setOpEntityType] = useState("PROJECT");
  const [opAgentId, setOpAgentId] = useState(() => `agt_${Date.now()}`);
  const [opAssignmentId, setOpAssignmentId] = useState(() => `asn_${Date.now()}`);
  const [opPrincipalKind, setOpPrincipalKind] = useState<"PERSON" | "ENTITY" | "AGENT">("PERSON");
  const [opPrincipalId, setOpPrincipalId] = useState("");
  const [opGrantId, setOpGrantId] = useState(() => `cap_${Date.now()}`);
  const [opGrantEffect, setOpGrantEffect] = useState<"ALLOW" | "DENY">("ALLOW");
  const [opGrantRight, setOpGrantRight] = useState<"READ" | "WRITE" | "OWN" | "ACT">("READ");
  const [submittingOp, setSubmittingOp] = useState(false);
  const [opResult, setOpResult] = useState<string | null>(null);

  const activeSigner = activeSignerId ? signerKeys[activeSignerId] : null;
  const resolvedNetworkId = summary?.network_id ?? networkId ?? "evechain";

  useEffect(() => {
    if (!focusId) return;
    if (focusId.startsWith("per_")) {
      setReadMode("person");
      setTargetId(focusId);
    } else if (focusId.startsWith("ent_")) {
      setReadMode("entity");
      setTargetId(focusId);
      setScopeEntityId(focusId);
    }
  }, [focusId]);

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

  async function signAndReadWithActiveKey() {
    if (!activeSigner) {
      onNotify?.("error", "Unlock or generate an Ed25519 signer in Wallets first.");
      onOpenWallets?.();
      return;
    }
    const cleanTarget = targetId.trim();
    const effectiveEntityId =
      readMode === "entity" ? cleanTarget : (scopeEntityId.trim() || cleanTarget);
    if (!cleanTarget || !effectiveEntityId) {
      setReadError(
        readMode === "person"
          ? "Enter Person ID (per_...) and its Personal Entity ID (ent_...) for scope signature."
          : "Enter Entity ID (ent_...) first.",
      );
      return;
    }
    setReading(true);
    setReadError(null);
    setReadData(null);
    try {
      const signed = await signWeb4ReadRequestClient({
        privateKeyHex: activeSigner.private_key_hex,
        actorPubkey: activeSigner.public_key_hex,
        networkId: resolvedNetworkId,
        resourceKind: "ENTITY",
        resourceId: effectiveEntityId,
      });
      setActorPubkey(signed.actor_pubkey);
      setTimestamp(String(signed.timestamp_ms));
      setSignature(signed.signature);

      const endpoint =
        readMode === "entity"
          ? `/api/web4/read/entities/${encodeURIComponent(cleanTarget)}`
          : `/api/web4/read/persons/${encodeURIComponent(cleanTarget)}`;
      const response = await fetch(endpoint, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(signed),
      });
      const data = (await response.json()) as SignedWeb4ReadPayload & { error?: string };
      if (!response.ok) throw new Error(data.error ?? `Signed READ returned HTTP ${response.status}`);
      setReadData(data);
    } catch (cause) {
      setReadError(cause instanceof Error ? cause.message : String(cause));
    } finally {
      setReading(false);
    }
  }

  async function submitManualRead(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setReading(true);
    setReadError(null);
    setReadData(null);
    try {
      if (!summary?.web4_enabled) throw new Error("Web4 is not enabled on this network.");
      const endpoint =
        readMode === "entity"
          ? `/api/web4/read/entities/${encodeURIComponent(targetId.trim())}`
          : `/api/web4/read/persons/${encodeURIComponent(targetId.trim())}`;
      const response = await fetch(endpoint, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          network_id: summary.network_id,
          actor_pubkey: actorPubkey.trim(),
          timestamp_ms: Number(timestamp),
          signature: signature.trim(),
        }),
      });
      const data = (await response.json()) as SignedWeb4ReadPayload & { error?: string };
      if (!response.ok) throw new Error(data.error ?? `Signed READ returned HTTP ${response.status}`);
      setReadData(data);
    } catch (cause) {
      setReadError(cause instanceof Error ? cause.message : String(cause));
    } finally {
      setReading(false);
    }
  }

  async function handleWeb4OperationSubmit(e: FormEvent) {
    e.preventDefault();
    if (!activeSigner) {
      onNotify?.("error", "Unlock or generate an Ed25519 signer in Wallets first.");
      onOpenWallets?.();
      return;
    }
    setSubmittingOp(true);
    setOpResult(null);
    try {
      const now = Date.now();
      let operation: { op: string; payload: Record<string, unknown> };
      if (opMode === "CreateEntity") {
        operation = {
          op: "CreateEntity",
          payload: {
            entity_id: opEntityId.trim(),
            entity_type: opEntityType,
            name: opEntityName.trim(),
            parent_entity_id: null,
            metadata: {},
          },
        };
      } else if (opMode === "RegisterAgent") {
        operation = {
          op: "RegisterAgent",
          payload: {
            agent_id: opAgentId.trim(),
            controller: { kind: opPrincipalKind, id: opPrincipalId.trim() },
            metadata: {},
          },
        };
      } else if (opMode === "AssignAgent") {
        operation = {
          op: "AssignAgent",
          payload: {
            assignment_id: opAssignmentId.trim(),
            entity_id: opEntityId.trim(),
            agent_id: opAgentId.trim(),
            capability_grant_ids: opGrantId.trim() ? [opGrantId.trim()] : [],
            expires_at_ms: null,
          },
        };
      } else if (opMode === "GrantCapability") {
        operation = {
          op: "GrantCapability",
          payload: {
            grant: {
              grant_id: opGrantId.trim(),
              issuer: { kind: "PERSON", id: opPrincipalId.trim() },
              subject: { kind: opPrincipalKind, id: opAgentId.trim() },
              scope: { resource_kind: "ENTITY", resource_id: opEntityId.trim() },
              rights: [opGrantRight],
              effect: opGrantEffect,
              constraints: {
                allowed_operations: [],
                not_before_ms: null,
                expires_at_ms: null,
                max_amount_per_operation: null,
                allow_delegation: false,
              },
              parent_grant_id: null,
              delegation_depth: 0,
              created_at_ms: now,
              revoked_at_ms: null,
            },
          },
        };
      } else {
        operation = {
          op: "RevokeCapability",
          payload: {
            grant_id: opGrantId.trim(),
          },
        };
      }

      const envelope = await signTransactionEnvelopeClient({
        privateKeyHex: activeSigner.private_key_hex,
        actorPubkey: activeSigner.public_key_hex,
        networkId: resolvedNetworkId,
        requestId: `w4_${opMode}_${now}`,
        nonce: now,
        timestampMs: now,
        operation,
      });

      const res = await fetch("/api/web4/operations", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(envelope),
      });
      const data = (await res.json()) as { entity_id?: string; error?: string };
      if (!res.ok) {
        const msg = data.error ?? `${opMode} rejected`;
        setOpResult(`Error: ${msg}`);
        onNotify?.("error", msg);
        return;
      }
      setOpResult(JSON.stringify(data, null, 2));
      await refresh();
      if (onRefresh) await onRefresh();
      onNotify?.("success", `Committed Web4 ${opMode}`);
    } catch (err) {
      const msg = err instanceof Error ? err.message : "Web4 operation failed";
      setOpResult(`Error: ${msg}`);
      onNotify?.("error", msg);
    } finally {
      setSubmittingOp(false);
    }
  }

  return (
    <div className="space-y-6">
      {/* Header & Refresh */}
      <section className="flex flex-wrap items-start justify-between gap-3 border border-slate-200 bg-white p-5">
        <div>
          <div className="flex items-center gap-1.5 text-[11px] font-semibold uppercase tracking-[0.14em] text-blue-700">
            <ShieldCheck className="h-3.5 w-3.5" />
            <span>Web4 Authorization &amp; Identity Model</span>
          </div>
          <h2 className="mt-1 text-lg font-semibold text-slate-950">
            Principals, Entities, Agents &amp; Capability Grants
          </h2>
          <p className="mt-1 max-w-3xl text-xs leading-relaxed text-slate-600">
            Evechain separates Participants (network membership), Persons (root identities), Entities (owned objects), and Agents (delegated actors). Explicit DENY grants always override ALLOW; agent existence never implies authority without an active assignment and capability grant.
          </p>
        </div>
        <button
          type="button"
          onClick={() => void refresh()}
          disabled={loading}
          className="inline-flex items-center gap-1.5 border border-slate-300 bg-white px-3 py-2 text-xs font-medium text-slate-700 hover:bg-slate-50 disabled:opacity-50"
        >
          <RefreshCw className={`h-3.5 w-3.5 ${loading ? "animate-spin" : ""}`} />
          <span>{loading ? "Refreshing..." : "Refresh Web4"}</span>
        </button>
      </section>

      {error && (
        <div role="alert" className="border border-amber-200 bg-amber-50 p-4 text-xs text-amber-950">
          Web4 summary unavailable: {error}
        </div>
      )}

      {summary && (
        <>
          <div className="flex flex-wrap items-center gap-3 text-xs">
            <span className="font-mono text-slate-600">Network: {summary.network_id}</span>
            <VerificationTag status={summary.web4_enabled ? "ACTIVE" : "OFFLINE"} />
            <span className="text-slate-500">
              Private Web4 entity/person rosters are never exposed unauthenticated.
            </span>
          </div>

          <div className="grid grid-cols-2 border border-slate-200 bg-white md:grid-cols-5">
            {Object.entries(summary.counts).map(([label, count]) => (
              <div key={label} className="border-b border-r border-slate-200 p-4 last:border-r-0 md:border-b-0">
                <div className="text-[10px] font-medium uppercase tracking-wider text-slate-500">
                  {label.replaceAll("_", " ")}
                </div>
                <div className="mt-1 font-mono text-2xl font-semibold tabular-nums text-slate-950">
                  {count}
                </div>
              </div>
            ))}
          </div>
        </>
      )}

      <div className="grid grid-cols-1 gap-6 xl:grid-cols-3">
        {/* Signed Web4 READ Inspector */}
        <section className="space-y-4 border border-slate-200 bg-white p-5 xl:col-span-2">
          <div className="flex flex-wrap items-center justify-between gap-2 border-b border-slate-200 pb-3.5">
            <div>
              <h3 className="text-sm font-semibold text-slate-900">
                Signed Web4 Private READ Inspector (vnetwork/web4/read/v1)
              </h3>
              <p className="text-xs text-slate-500">
                Cryptographically prove READ authority to inspect a Person or Entity record, its Agents, Assignments, and Grants
              </p>
            </div>
            <div className="flex border border-slate-200 bg-slate-50 p-0.5 text-xs">
              <button
                type="button"
                onClick={() => setReadMode("entity")}
                className={`px-2.5 py-1 font-medium ${readMode === "entity" ? "bg-white text-slate-900" : "text-slate-500"}`}
              >
                Entity (ent_...)
              </button>
              <button
                type="button"
                onClick={() => setReadMode("person")}
                className={`px-2.5 py-1 font-medium ${readMode === "person" ? "bg-white text-slate-900" : "text-slate-500"}`}
              >
                Person (per_...)
              </button>
            </div>
          </div>

          <form onSubmit={submitManualRead} className="grid gap-3 text-xs md:grid-cols-2">
            <label className="space-y-1 text-slate-700">
              <span>{readMode === "entity" ? "Target Entity ID" : "Target Person ID"}</span>
              <input
                required
                value={targetId}
                onChange={(e) => setTargetId(e.target.value)}
                className="w-full border border-slate-300 px-3 py-2 font-mono text-xs"
                placeholder={readMode === "entity" ? "ent_..." : "per_..."}
              />
            </label>

            {readMode === "person" ? (
              <label className="space-y-1 text-slate-700">
                <span>Personal Entity ID (for ENTITY scope signature)</span>
                <input
                  value={scopeEntityId}
                  onChange={(e) => setScopeEntityId(e.target.value)}
                  className="w-full border border-slate-300 px-3 py-2 font-mono text-xs"
                  placeholder="ent_... (personal_entity_id)"
                />
              </label>
            ) : (
              <label className="space-y-1 text-slate-700">
                <span>Timestamp (ms)</span>
                <input
                  required
                  inputMode="numeric"
                  value={timestamp}
                  onChange={(e) => setTimestamp(e.target.value)}
                  className="w-full border border-slate-300 px-3 py-2 font-mono text-xs"
                />
              </label>
            )}

            <label className="space-y-1 text-slate-700">
              <span>Actor Public Key (hex)</span>
              <input
                required
                value={actorPubkey}
                onChange={(e) => setActorPubkey(e.target.value)}
                className="w-full border border-slate-300 px-3 py-2 font-mono text-xs"
                placeholder="64 hexadecimal characters"
              />
            </label>

            {readMode === "person" && (
              <label className="space-y-1 text-slate-700">
                <span>Timestamp (ms)</span>
                <input
                  required
                  inputMode="numeric"
                  value={timestamp}
                  onChange={(e) => setTimestamp(e.target.value)}
                  className="w-full border border-slate-300 px-3 py-2 font-mono text-xs"
                />
              </label>
            )}

            <label className="space-y-1 text-slate-700 md:col-span-2">
              <span>Ed25519 Signature (hex)</span>
              <textarea
                required
                rows={2}
                value={signature}
                onChange={(e) => setSignature(e.target.value)}
                className="w-full border border-slate-300 px-3 py-2 font-mono text-xs"
                placeholder="Signature over canonical vnetwork/web4/read/v1 bytes"
              />
            </label>

            <div className="flex flex-wrap items-center gap-2 md:col-span-2">
              <button
                type="button"
                onClick={() => void signAndReadWithActiveKey()}
                disabled={reading || (summary ? !summary.web4_enabled : false)}
                className="inline-flex items-center gap-1.5 bg-blue-600 px-4 py-2 text-xs font-medium text-white hover:bg-blue-700 disabled:opacity-50"
              >
                <KeyRound className="h-3.5 w-3.5" />
                <span>
                  {reading
                    ? "Signing & Verifying..."
                    : activeSigner
                      ? `Sign & Inspect (${activeSigner.label})`
                      : "Sign with Browser Keypair"}
                </span>
              </button>
              <button
                type="submit"
                disabled={reading || (summary ? !summary.web4_enabled : false)}
                className="border border-slate-300 bg-slate-900 px-4 py-2 text-xs font-medium text-white hover:bg-slate-800 disabled:opacity-50"
              >
                Submit Manual Signature
              </button>
              <button
                type="button"
                onClick={() => setTimestamp(Date.now().toString())}
                className="border border-slate-300 bg-white px-3 py-2 text-xs text-slate-700 hover:bg-slate-50"
              >
                Refresh Timestamp
              </button>
            </div>
          </form>

          {readError && (
            <div role="alert" className="border border-red-200 bg-red-50 p-3 text-xs text-red-800">
              {readError}
            </div>
          )}

          {readData && (
            <div className="space-y-4 border-t border-slate-200 pt-4 text-xs">
              {readData.person && (
                <div className="border border-slate-200 bg-slate-50 p-3">
                  <div className="flex items-center gap-1.5 font-semibold text-slate-900">
                    <UserCheck className="h-3.5 w-3.5 text-emerald-600" />
                    <span>Person · {readData.person.display_name}</span>
                  </div>
                  <div className="mt-1 grid grid-cols-1 gap-1 font-mono text-[11px] text-slate-600 sm:grid-cols-2">
                    <div>person_id: {readData.person.person_id}</div>
                    <div>participant_id: {readData.person.participant_id}</div>
                    <div>personal_entity_id: {readData.person.personal_entity_id}</div>
                    <div>personal_agent_id: {readData.person.personal_agent_id}</div>
                  </div>
                </div>
              )}

              {readData.entity && (
                <div className="border border-slate-200 p-3">
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <div>
                      <span className="font-semibold text-slate-900">{readData.entity.name}</span>{" "}
                      <span className="font-mono text-slate-500">({readData.entity.entity_type})</span>
                    </div>
                    <VerificationTag status={readData.entity.status} />
                  </div>
                  <div className="mt-2 flex flex-wrap gap-4 font-mono text-[11px] text-slate-600">
                    <span>owner: {readData.entity.owner.kind}:{shortenHash(readData.entity.owner.id, 10, 6)}</span>
                    <span>controller: {readData.entity.controller.kind}:{shortenHash(readData.entity.controller.id, 10, 6)}</span>
                    <span>v{readData.entity.version}</span>
                  </div>
                </div>
              )}

              {readData.capabilities && readData.capabilities.length > 0 && (
                <div className="border border-slate-200">
                  <div className="border-b border-slate-200 bg-slate-50 px-3 py-2 font-mono text-[10px] font-semibold uppercase text-slate-500">
                    Capability Grants ({readData.capabilities.length})
                  </div>
                  <div className="divide-y divide-slate-100 font-mono text-[11px]">
                    {readData.capabilities.map((g) => (
                      <div key={g.grant_id} className="flex flex-wrap items-center justify-between gap-2 px-3 py-2">
                        <span>
                          <span className={g.effect === "DENY" ? "font-bold text-red-700" : "font-bold text-emerald-700"}>
                            {g.effect}
                          </span>{" "}
                          [{g.rights.join(", ")}] -&gt; {g.subject.kind}:{g.subject.id}
                        </span>
                        <HashChip value={g.grant_id} head={8} tail={4} />
                      </div>
                    ))}
                  </div>
                </div>
              )}

              <pre className="max-h-72 overflow-auto bg-slate-950 p-3.5 font-mono text-[11px] leading-relaxed text-emerald-100">
                {JSON.stringify(readData, null, 2)}
              </pre>
            </div>
          )}
        </section>

        {/* Signed Web4 Governance Operations Console */}
        <section className="h-fit border border-slate-200 bg-white">
          <div className="border-b border-slate-200 px-5 py-3.5">
            <div className="flex items-center gap-1.5">
              <Lock className="h-3.5 w-3.5 text-blue-600" />
              <h3 className="text-sm font-semibold text-slate-900">Signed Web4 Operations</h3>
            </div>
            <p className="text-xs text-slate-500">Submitted via /v1/web4/operations</p>
          </div>

          <div className="grid grid-cols-2 border-b border-slate-200 bg-slate-50 text-[11px] font-medium">
            {(
              [
                "CreateEntity",
                "RegisterAgent",
                "AssignAgent",
                "GrantCapability",
                "RevokeCapability",
              ] as const
            ).map((modeName) => (
              <button
                key={modeName}
                type="button"
                onClick={() => setOpMode(modeName)}
                className={`border-b border-r border-slate-200 py-2 text-center ${
                  opMode === modeName ? "bg-white font-semibold text-blue-600" : "text-slate-600"
                }`}
              >
                {modeName}
              </button>
            ))}
          </div>

          <form onSubmit={handleWeb4OperationSubmit} className="space-y-3 p-5 text-xs">
            <div className="border border-slate-200 bg-slate-50 p-2 font-mono text-[11px] text-slate-700">
              Signer: {activeSigner ? activeSigner.label : "No active signer selected"}
            </div>

            {(opMode === "CreateEntity" || opMode === "AssignAgent" || opMode === "GrantCapability") && (
              <div>
                <label className="mb-1 block font-medium text-slate-700">Entity ID</label>
                <input
                  required
                  value={opEntityId}
                  onChange={(e) => setOpEntityId(e.target.value)}
                  className="w-full border border-slate-300 px-2.5 py-2 font-mono text-xs"
                />
              </div>
            )}

            {opMode === "CreateEntity" && (
              <>
                <div>
                  <label className="mb-1 block font-medium text-slate-700">Entity Name</label>
                  <input
                    required
                    value={opEntityName}
                    onChange={(e) => setOpEntityName(e.target.value)}
                    placeholder="Operations Treasury"
                    className="w-full border border-slate-300 px-2.5 py-2 text-xs"
                  />
                </div>
                <div>
                  <label className="mb-1 block font-medium text-slate-700">Entity Type</label>
                  <select
                    value={opEntityType}
                    onChange={(e) => setOpEntityType(e.target.value)}
                    className="w-full border border-slate-300 bg-white px-2.5 py-2 font-mono text-xs"
                  >
                    {["PROJECT", "ORGANIZATION", "BUSINESS", "DAO", "GROUP", "INSTITUTION", "OTHER"].map((t) => (
                      <option key={t} value={t}>
                        {t}
                      </option>
                    ))}
                  </select>
                </div>
              </>
            )}

            {(opMode === "RegisterAgent" || opMode === "AssignAgent" || opMode === "GrantCapability") && (
              <div>
                <label className="mb-1 block font-medium text-slate-700">Agent ID</label>
                <input
                  required
                  value={opAgentId}
                  onChange={(e) => setOpAgentId(e.target.value)}
                  className="w-full border border-slate-300 px-2.5 py-2 font-mono text-xs"
                />
              </div>
            )}

            {opMode === "AssignAgent" && (
              <div>
                <label className="mb-1 block font-medium text-slate-700">Assignment ID</label>
                <input
                  required
                  value={opAssignmentId}
                  onChange={(e) => setOpAssignmentId(e.target.value)}
                  className="w-full border border-slate-300 px-2.5 py-2 font-mono text-xs"
                />
              </div>
            )}

            {(opMode === "RegisterAgent" || opMode === "GrantCapability") && (
              <div className="grid grid-cols-2 gap-2">
                <div>
                  <label className="mb-1 block font-medium text-slate-700">
                    {opMode === "RegisterAgent" ? "Controller Kind" : "Subject Kind"}
                  </label>
                  <select
                    value={opPrincipalKind}
                    onChange={(e) => setOpPrincipalKind(e.target.value as "PERSON" | "ENTITY" | "AGENT")}
                    className="w-full border border-slate-300 bg-white px-2 py-2 font-mono text-xs"
                  >
                    <option value="PERSON">PERSON</option>
                    <option value="ENTITY">ENTITY</option>
                    <option value="AGENT">AGENT</option>
                  </select>
                </div>
                <div>
                  <label className="mb-1 block font-medium text-slate-700">
                    {opMode === "RegisterAgent" ? "Controller ID" : "Issuer Person ID"}
                  </label>
                  <input
                    required
                    value={opPrincipalId}
                    onChange={(e) => setOpPrincipalId(e.target.value)}
                    placeholder="per_..."
                    className="w-full border border-slate-300 px-2 py-2 font-mono text-xs"
                  />
                </div>
              </div>
            )}

            {(opMode === "AssignAgent" || opMode === "GrantCapability" || opMode === "RevokeCapability") && (
              <div>
                <label className="mb-1 block font-medium text-slate-700">Capability Grant ID</label>
                <input
                  required={opMode !== "AssignAgent"}
                  value={opGrantId}
                  onChange={(e) => setOpGrantId(e.target.value)}
                  className="w-full border border-slate-300 px-2.5 py-2 font-mono text-xs"
                />
              </div>
            )}

            {opMode === "GrantCapability" && (
              <div className="grid grid-cols-2 gap-2">
                <div>
                  <label className="mb-1 block font-medium text-slate-700">Effect</label>
                  <select
                    value={opGrantEffect}
                    onChange={(e) => setOpGrantEffect(e.target.value as "ALLOW" | "DENY")}
                    className="w-full border border-slate-300 bg-white px-2 py-2 font-mono text-xs"
                  >
                    <option value="ALLOW">ALLOW</option>
                    <option value="DENY">DENY</option>
                  </select>
                </div>
                <div>
                  <label className="mb-1 block font-medium text-slate-700">Right</label>
                  <select
                    value={opGrantRight}
                    onChange={(e) => setOpGrantRight(e.target.value as "READ" | "WRITE" | "OWN" | "ACT")}
                    className="w-full border border-slate-300 bg-white px-2 py-2 font-mono text-xs"
                  >
                    <option value="READ">READ</option>
                    <option value="WRITE">WRITE</option>
                    <option value="ACT">ACT</option>
                    <option value="OWN">OWN</option>
                  </select>
                </div>
              </div>
            )}

            <button
              type="submit"
              disabled={submittingOp || !activeSigner}
              className="w-full bg-blue-600 px-4 py-2.5 text-xs font-medium text-white hover:bg-blue-700 disabled:opacity-50"
            >
              {submittingOp ? "Submitting..." : `Sign & Submit ${opMode}`}
            </button>

            {opResult && (
              <pre className="max-h-40 overflow-auto border border-slate-200 bg-slate-50 p-2.5 font-mono text-[11px] text-slate-800">
                {opResult}
              </pre>
            )}
          </form>
        </section>
      </div>
    </div>
  );
}
