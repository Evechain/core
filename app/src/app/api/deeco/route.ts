import { NextResponse } from "next/server";
import { fetchNetworkApiJson } from "@/lib/server/network-proxy";

export const runtime = "nodejs";
export const dynamic = "force-dynamic";

export async function GET() {
  const upstream = await fetchNetworkApiJson<unknown[]>("/v1/deeco");
  if (!upstream.ok || !upstream.data) {
    return NextResponse.json(
      { economies: [], error: upstream.error ?? "Rust node unreachable" },
      { status: upstream.status },
    );
  }
  const economies = Array.isArray(upstream.data) ? upstream.data : [];
  return NextResponse.json({ economies });
}
