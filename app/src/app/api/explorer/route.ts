import { NextResponse } from "next/server";
import {
  fetchNetworkExplorerSnapshot,
  parseExplorerNetworkProfile,
} from "@/lib/server/network-proxy";

export const runtime = "nodejs";
export const dynamic = "force-dynamic";

export async function GET(request: Request) {
  const { searchParams } = new URL(request.url);
  const profile = parseExplorerNetworkProfile(searchParams.get("network"));
  const snapshot = await fetchNetworkExplorerSnapshot(profile);
  return NextResponse.json(snapshot, {
    status: snapshot.reachable ? 200 : snapshot.configured ? 502 : 503,
    headers: { "Cache-Control": "no-store, max-age=0" },
  });
}
