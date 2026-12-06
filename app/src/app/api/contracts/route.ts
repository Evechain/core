import { NextResponse } from "next/server";
import { fetchNetworkApiJson } from "@/lib/server/network-proxy";

export const runtime = "nodejs";
export const dynamic = "force-dynamic";

export async function GET() {
  const upstream = await fetchNetworkApiJson<Record<string, unknown>>("/v1/contracts");
  if (!upstream.ok || !upstream.data) {
    return NextResponse.json(
      { contracts: [], count: 0, error: upstream.error ?? "Rust node unreachable" },
      { status: upstream.status },
    );
  }
  return NextResponse.json(upstream.data);
}
