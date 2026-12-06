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
  const upstream = await fetchNetworkApiJson<unknown[]>(
    "/v1/deeco",
    undefined,
    profile,
  );
  if (!upstream.ok || !upstream.data) {
    return NextResponse.json(
      { economies: [], error: upstream.error ?? "DeEco API unavailable", profile },
      { status: upstream.status },
    );
  }
  return NextResponse.json(
    {
      economies: Array.isArray(upstream.data) ? upstream.data : [],
      profile,
    },
    { headers: { "Cache-Control": "no-store, max-age=0" } },
  );
}
