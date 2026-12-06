import { NextResponse } from "next/server";
import { postNetworkApiJson } from "@/lib/server/network-proxy";

export const runtime = "nodejs";
export const dynamic = "force-dynamic";

export async function POST(request: Request) {
  const body = (await request.json().catch(() => ({}))) as Record<string, unknown>;
  if (!body.signature || !body.actor_pubkey || !body.operation) {
    return NextResponse.json(
      { error: "Signed Web4 operation envelope (actor_pubkey, signature, network_id, nonce, timestamp_ms, operation) is required" },
      { status: 400 },
    );
  }
  const upstream = await postNetworkApiJson("/v1/web4/operations", body);
  return NextResponse.json(
    upstream.data ?? { error: upstream.error ?? "Web4 operation rejected" },
    { status: upstream.ok ? 200 : upstream.status },
  );
}
