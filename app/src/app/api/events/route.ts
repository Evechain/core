import { NextResponse } from "next/server";
import { fetchNetworkApiJson } from "@/lib/server/network-proxy";

export const runtime = "nodejs";
export const dynamic = "force-dynamic";

export async function GET(request: Request) {
  const { searchParams } = new URL(request.url);
  const rawLimit = Number(searchParams.get("limit") ?? 100);
  const rawOffset = Number(searchParams.get("offset") ?? 0);
  const limit = Number.isFinite(rawLimit) ? Math.min(Math.max(Math.trunc(rawLimit), 1), 500) : 100;
  const offset = Number.isFinite(rawOffset) ? Math.max(Math.trunc(rawOffset), 0) : 0;

  const upstream = await fetchNetworkApiJson<
    unknown[] | {
      events?: unknown[];
      total?: number;
      count?: number;
      offset?: number;
      limit?: number;
      has_more?: boolean;
      next_offset?: number | null;
      event_history_root?: string | null;
      height?: number;
      network_id?: string;
    }
  >(`/v1/ledger/events?limit=${limit}&offset=${offset}`);

  if (!upstream.ok || !upstream.data) {
    return NextResponse.json(
      { events: [], total: 0, offset, limit, has_more: false, error: upstream.error ?? "Rust node unreachable" },
      { status: upstream.status },
    );
  }
  if (Array.isArray(upstream.data)) {
    return NextResponse.json({
      events: upstream.data,
      total: upstream.data.length,
      offset,
      limit,
      has_more: false,
    });
  }
  const events = Array.isArray(upstream.data.events) ? upstream.data.events : [];
  return NextResponse.json({
    ...upstream.data,
    events,
  });
}
