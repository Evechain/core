import { NextResponse } from "next/server";
import {
  fetchNetworkApiJson,
  parseExplorerNetworkProfile,
} from "@/lib/server/network-proxy";

export const runtime = "nodejs";
export const dynamic = "force-dynamic";

export async function GET(request: Request) {
  const { searchParams } = new URL(request.url);
  const profile = parseExplorerNetworkProfile(searchParams.get("network"));
  const [replayRes, proofsRes] = await Promise.all([
    fetchNetworkApiJson<{
      valid?: boolean;
      events_replayed?: number;
      replayed_state_root?: string;
      live_state_root?: string;
      replayed_replay_hash?: string;
      live_replay_hash?: string;
    }>("/v1/ledger/replay", undefined, profile),
    fetchNetworkApiJson<{
      chain_valid?: boolean;
      state_root?: string;
      replay_hash?: string;
      event_count?: number;
      height?: number;
    }>("/v1/ledger/proofs", undefined, profile),
  ]);

  if (!replayRes.ok || !replayRes.data) {
    return NextResponse.json({
      error: replayRes.error ?? "Node replay endpoint unavailable",
      matches_stored_state: false,
      verification_status: "UNAVAILABLE",
      profile,
    }, { status: replayRes.status });
  }

  const replay = replayRes.data;
  const reasons: string[] = [];
  if (replay.valid !== true) reasons.push("Deterministic replay did not return valid=true");
  if (!replay.replayed_state_root || replay.replayed_state_root !== replay.live_state_root) {
    reasons.push("Replayed state root does not match the stored state root");
  }
  if (!replay.replayed_replay_hash || replay.replayed_replay_hash !== replay.live_replay_hash) {
    reasons.push("Replayed ledger hash does not match the stored replay hash");
  }
  if (!proofsRes.ok || !proofsRes.data) {
    reasons.push("Ledger proof report is unavailable");
  } else if (proofsRes.data.chain_valid !== true) {
    reasons.push("Ledger event-chain proof verification failed");
  }

  const verified = reasons.length === 0;
  const missingProofs = !proofsRes.ok || !proofsRes.data;
  const status = verified ? "VERIFIED" :
    missingProofs && replay.valid === true ? "UNVERIFIED" : "INVALID";

  return NextResponse.json({
    profile,
    verification_status: status,
    matches_stored_state: verified,
    events_replayed: Number(replay.events_replayed ?? 0),
    replayed_state_root: replay.replayed_state_root ?? null,
    live_state_root: replay.live_state_root ?? null,
    replayed_replay_hash: replay.replayed_replay_hash ?? null,
    live_replay_hash: replay.live_replay_hash ?? null,
    proof_chain_valid: proofsRes.data?.chain_valid ?? null,
    height: proofsRes.data?.height ?? null,
    event_count: proofsRes.data?.event_count ?? replay.events_replayed ?? null,
    mismatch_reasons: reasons,
  }, { headers: { "Cache-Control": "no-store, max-age=0" } });
}
