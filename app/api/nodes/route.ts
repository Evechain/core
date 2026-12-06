import { NextResponse } from "next/server";
import { fetchNetworkApiJson } from "@/lib/server/network-proxy";

export const runtime = "nodejs";
export const dynamic = "force-dynamic";

export async function GET() {
  const upstream = await fetchNetworkApiJson<Record<string, unknown>>("/v1/nodes");
  if (!upstream.ok || !upstream.data) {
    return NextResponse.json(
      { local_node: null, connected_p2p_peers: [], registered_nodes: [], error: upstream.error ?? "Rust node unreachable" },
      { status: upstream.status },
    );
  }
  return NextResponse.json(upstream.data);
}
