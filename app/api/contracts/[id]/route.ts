import { NextResponse } from "next/server";
import { fetchNetworkApiJson } from "@/lib/server/network-proxy";

export const runtime = "nodejs";
export const dynamic = "force-dynamic";

export async function GET(
  _request: Request,
  context: { params: Promise<{ id: string }> },
) {
  const { id } = await context.params;
  const upstream = await fetchNetworkApiJson<Record<string, unknown>>(
    `/v1/contracts/${encodeURIComponent(id)}`,
  );
  if (!upstream.ok || !upstream.data) {
    return NextResponse.json(
      { error: upstream.error ?? `Contract '${id}' not found` },
      { status: upstream.status },
    );
  }
  return NextResponse.json({ contract: upstream.data });
}
