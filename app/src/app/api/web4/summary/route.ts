import { NextResponse } from "next/server";
import { fetchNetworkApiJson } from "@/lib/server/network-proxy";

export const runtime = "nodejs";
export const dynamic = "force-dynamic";

export async function GET() {
  const result = await fetchNetworkApiJson("/v1/web4/summary");
  return NextResponse.json(
    result.data ?? { error: result.error ?? "Web4 API is unavailable" },
    { status: result.ok ? 200 : result.status },
  );
}
