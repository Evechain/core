import { NextResponse } from "next/server";
import {
  fetchNetworkApiJson,
  fetchNetworkExplorerSnapshot,
  mapNetworkSnapshotToWorkbenchProps,
  parseExplorerNetworkProfile,
} from "@/lib/server/network-proxy";

export const runtime = "nodejs";
export const dynamic = "force-dynamic";

export interface SearchHit {
  category:
    | "space"
    | "region"
    | "wallet"
    | "token"
    | "node"
    | "peer"
    | "participant"
    | "signer"
    | "contract"
    | "loan"
    | "program"
    | "event"
    | "certificate"
    | "transaction"
    | "deeco";
  id: string;
  title: string;
  subtitle: string;
  tab:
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
  exact: boolean;
}

export async function GET(request: Request) {
  const { searchParams } = new URL(request.url);
  const profile = parseExplorerNetworkProfile(searchParams.get("network"));
  const rawQuery = (searchParams.get("q") ?? "").trim();
  if (!rawQuery) {
    return NextResponse.json({
      query: "",
      reachable: true,
      results: [] as SearchHit[],
      hint: "Enter an identifier, symbol, pubkey prefix, hash, or name.",
    });
  }

  const q = rawQuery.toLowerCase();
  const snapshot = await fetchNetworkExplorerSnapshot(profile);
  if (!snapshot.reachable) {
    return NextResponse.json(
      {
        query: rawQuery,
        reachable: false,
        results: [] as SearchHit[],
        error: snapshot.error ?? "Authoritative Rust node is unreachable.",
      },
      { status: 503 },
    );
  }

  const mapped = mapNetworkSnapshotToWorkbenchProps(snapshot);
  const results: SearchHit[] = [];

  for (const s of mapped.initialSpaces) {
    if (
      s.space_id.toLowerCase().includes(q) ||
      s.name.toLowerCase().includes(q) ||
      s.owner_pubkey.toLowerCase().includes(q)
    ) {
      results.push({
        category: "space",
        id: s.space_id,
        title: s.name || s.space_id,
        subtitle: `${s.space_id} · ${s.visibility}${s.ghost ? " · Ghost" : ""}`,
        tab: "regions",
        exact: s.space_id.toLowerCase() === q || s.name.toLowerCase() === q,
      });
    }
  }

  for (const r of mapped.initialRegions) {
    if (
      r.region_id.toLowerCase().includes(q) ||
      r.region_name.toLowerCase().includes(q) ||
      (r.region_prefix ?? "").toLowerCase().includes(q) ||
      r.creator_public_key.toLowerCase().includes(q)
    ) {
      results.push({
        category: "region",
        id: r.region_id,
        title: `${r.region_name}${r.region_prefix ? ` (${r.region_prefix})` : ""}`,
        subtitle: `${r.region_id} · ${r.visibility}${r.ghost ? " · Ghost" : ""}`,
        tab: "regions",
        exact: r.region_id.toLowerCase() === q || r.region_name.toLowerCase() === q,
      });
    }
  }

  for (const w of mapped.initialWallets) {
    if (
      w.wallet_id.toLowerCase().includes(q) ||
      w.label.toLowerCase().includes(q) ||
      w.public_key_hex.toLowerCase().includes(q)
    ) {
      results.push({
        category: "wallet",
        id: w.wallet_id,
        title: w.label || w.wallet_id,
        subtitle: `${w.wallet_id} · ${w.balances.length} asset(s) · rx=${w.receive_policy?.mode ?? "OPEN"}`,
        tab: "wallets",
        exact: w.wallet_id.toLowerCase() === q || w.public_key_hex.toLowerCase() === q,
      });
    }
  }

  for (const t of mapped.initialTokens) {
    if (
      t.token_id.toLowerCase().includes(q) ||
      t.symbol.toLowerCase().includes(q) ||
      t.name.toLowerCase().includes(q) ||
      t.authority_pubkey.toLowerCase().includes(q)
    ) {
      results.push({
        category: "token",
        id: t.token_id,
        title: `${t.symbol} — ${t.name}`,
        subtitle: `${t.token_id} · Supply ${t.total_supply} · ${t.conservation.verification_status}`,
        tab: "tokens",
        exact: t.token_id.toLowerCase() === q || t.symbol.toLowerCase() === q,
      });
    }
  }

  for (const n of mapped.initialNodes) {
    if (
      n.node_id.toLowerCase().includes(q) ||
      n.operator_pubkey.toLowerCase().includes(q) ||
      n.listen_addr.toLowerCase().includes(q) ||
      (n.node_kind ?? "").toLowerCase().includes(q)
    ) {
      results.push({
        category: "node",
        id: n.node_id,
        title: n.node_id,
        subtitle: `${n.node_kind ?? "NODE"} · sync h=${n.sync_height ?? 0} · ${n.healthy === false ? "unhealthy" : "healthy"}`,
        tab: "nodes",
        exact: n.node_id.toLowerCase() === q || n.operator_pubkey.toLowerCase() === q,
      });
    }
  }

  for (const peer of mapped.initialPeers ?? []) {
    if (
      peer.peer_id.toLowerCase().includes(q) ||
      (peer.node_id ?? "").toLowerCase().includes(q) ||
      peer.addresses.some((a) => a.toLowerCase().includes(q))
    ) {
      results.push({
        category: "peer",
        id: peer.peer_id,
        title: peer.node_id ?? peer.peer_id,
        subtitle: `Peer ${peer.peer_id} · ${peer.connected ? "connected" : "disconnected"} · h=${peer.sync_height}`,
        tab: "nodes",
        exact: peer.peer_id.toLowerCase() === q || (peer.node_id ?? "").toLowerCase() === q,
      });
    }
  }

  for (const p of mapped.initialParticipants) {
    if (
      p.participant_id.toLowerCase().includes(q) ||
      p.display_name.toLowerCase().includes(q) ||
      p.identity_pubkey.toLowerCase().includes(q)
    ) {
      results.push({
        category: "participant",
        id: p.participant_id,
        title: p.display_name || p.participant_id,
        subtitle: `${p.participant_id} · ${p.status ?? (p.active ? "ACTIVE" : "REVOKED")}`,
        tab: "nodes",
        exact: p.participant_id.toLowerCase() === q || p.identity_pubkey.toLowerCase() === q,
      });
    }
  }

  for (const s of mapped.initialSigners) {
    if (
      s.node_id.toLowerCase().includes(q) ||
      s.label.toLowerCase().includes(q) ||
      s.public_key_hex.toLowerCase().includes(q)
    ) {
      results.push({
        category: "signer",
        id: s.node_id,
        title: s.label || s.node_id,
        subtitle: `Signer · weight ${s.weight} · ${s.active ? "active" : "inactive"}`,
        tab: "consensus",
        exact: s.node_id.toLowerCase() === q || s.public_key_hex.toLowerCase() === q,
      });
    }
  }

  for (const c of mapped.initialContracts) {
    if (
      c.contract_id.toLowerCase().includes(q) ||
      c.name.toLowerCase().includes(q) ||
      c.creator_pubkey.toLowerCase().includes(q)
    ) {
      results.push({
        category: "contract",
        id: c.contract_id,
        title: c.name || c.contract_id,
        subtitle: `${c.contract_id} · ${c.execution_count} execs · ${c.active ? "active" : "inactive"}`,
        tab: "vectors",
        exact: c.contract_id.toLowerCase() === q || c.name.toLowerCase() === q,
      });
    }
  }

  for (const l of mapped.initialLoans) {
    if (
      l.loan_id.toLowerCase().includes(q) ||
      l.name.toLowerCase().includes(q) ||
      l.token_id.toLowerCase().includes(q) ||
      l.lender_wallet_id.toLowerCase().includes(q) ||
      l.borrower_wallet_id.toLowerCase().includes(q)
    ) {
      results.push({
        category: "loan",
        id: l.loan_id,
        title: l.name || l.loan_id,
        subtitle: `${l.loan_id} · ${l.status} · principal ${l.principal}`,
        tab: "vectors",
        exact: l.loan_id.toLowerCase() === q || l.name.toLowerCase() === q,
      });
    }
  }

  for (const prog of mapped.initialPrograms) {
    if (
      prog.program_id.toLowerCase().includes(q) ||
      prog.file_name.toLowerCase().includes(q) ||
      prog.source_hash.toLowerCase().includes(q) ||
      prog.actor_pubkey.toLowerCase().includes(q)
    ) {
      results.push({
        category: "program",
        id: prog.program_id,
        title: prog.file_name || prog.program_id,
        subtitle: `${prog.program_id} · ${prog.status}`,
        tab: "sandbox",
        exact: prog.program_id.toLowerCase() === q || prog.source_hash.toLowerCase() === q,
      });
    }
  }

  for (const snap of mapped.initialSnapshots) {
    if (
      snap.snapshot_id.toLowerCase().includes(q) ||
      (snap.proposal_digest ?? "").toLowerCase().includes(q) ||
      snap.state_root.root_hash.toLowerCase().includes(q)
    ) {
      results.push({
        category: "certificate",
        id: snap.snapshot_id,
        title: snap.snapshot_id,
        subtitle: `Certificate · height ${snap.logical_clock} · ${snap.verification_status ?? "UNVERIFIED"}`,
        tab: "consensus",
        exact: snap.snapshot_id.toLowerCase() === q || (snap.proposal_digest ?? "").toLowerCase() === q,
      });
    }
  }

  for (const ev of mapped.initialEvents) {
    if (
      ev.event_hash.toLowerCase().includes(q) ||
      ev.event_id.toLowerCase().includes(q) ||
      ev.entity_id.toLowerCase().includes(q) ||
      ev.operation.type.toLowerCase().includes(q) ||
      ev.actor_public_key.toLowerCase().includes(q)
    ) {
      results.push({
        category: "event",
        id: ev.event_hash || ev.event_id,
        title: `${ev.operation.type} · #${ev.logical_clock}`,
        subtitle: `${ev.event_id} · ${ev.verification_status ?? "UNVERIFIED"}`,
        tab: "dag",
        exact: ev.event_hash.toLowerCase() === q || ev.event_id.toLowerCase() === q,
      });
    }
  }

  // Direct backend probes when query looks like a transaction or DeEco ID
  if (rawQuery.startsWith("tx_") || (results.length === 0 && rawQuery.length >= 6)) {
    const txRes = await fetchNetworkApiJson<Record<string, unknown>>(
      `/v1/transactions/${encodeURIComponent(rawQuery)}`,
      undefined,
      profile,
    );
    if (txRes.ok && txRes.data) {
      results.push({
        category: "transaction",
        id: rawQuery,
        title: `Transaction ${rawQuery}`,
        subtitle: `Status: ${String(txRes.data.status ?? txRes.data.lifecycle_status ?? "FOUND")}`,
        tab: "dag",
        exact: true,
      });
    }
  }

  if (rawQuery.startsWith("eco_") || results.length === 0) {
    const deecoRes = await fetchNetworkApiJson<Record<string, unknown>>(
      `/v1/deeco/${encodeURIComponent(rawQuery)}`,
      undefined,
      profile,
    );
    if (deecoRes.ok && deecoRes.data) {
      results.push({
        category: "deeco",
        id: rawQuery,
        title: String(deecoRes.data.name ?? rawQuery),
        subtitle: `DeEco Economy · ${rawQuery}`,
        tab: "tokens",
        exact: true,
      });
    }
  }

  results.sort((a, b) => Number(b.exact) - Number(a.exact));

  let hint: string | null = null;
  if (results.length === 0) {
    if (rawQuery.startsWith("ent_") || rawQuery.startsWith("per_") || rawQuery.startsWith("agt_")) {
      hint =
        "Web4 Persons, Entities, and Agents do not have a public list index. Open Web4 Identity to inspect this ID with a signed READ request.";
    } else {
      hint = "No matching records found in the live node snapshot or transaction lookup.";
    }
  }

  return NextResponse.json({
    query: rawQuery,
    reachable: true,
    results: results.slice(0, 60),
    hint,
  });
}
