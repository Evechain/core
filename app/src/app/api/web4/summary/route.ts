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
  const result = await fetchNetworkApiJson("/v1/web4/summary", undefined, profile);
  return NextResponse.json(
    result.data ?? {
      error: result.error ?? "Web4 public summary is unavailable",
      profile,
    },
    {
      status: result.ok ? 200 : result.status,
      headers: { "Cache-Control": "no-store, max-age=0" },
    },
  );
}
