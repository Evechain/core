import { NextResponse } from "next/server";
import {
  fetchNetworkApiJson,
  parseExplorerNetworkProfile,
} from "@/lib/server/network-proxy";

export const runtime = "nodejs";
export const dynamic = "force-dynamic";

type LedgerPage = {
  network_id?: string;
  height?: number;
  count?: number;
  total?: number;
  offset?: number;
  limit?: number;
  has_more?: boolean;
  next_offset?: number | null;
  event_history_root?: string;
  events?: unknown[];
};

export async function GET(request: Request) {
  const { searchParams } = new URL(request.url);
  const profile = parseExplorerNetworkProfile(searchParams.get("network"));
  const rawLimit = Number(searchParams.get("limit") ?? 100);
  const limit = Number.isFinite(rawLimit)
    ? Math.min(Math.max(Math.trunc(rawLimit), 1), 500)
    : 100;
  const tail = searchParams.get("tail") === "true";
  let offset = Number(searchParams.get("offset") ?? 0);
  if (tail) {
    const head = await fetchNetworkApiJson<LedgerPage>(
      "/v1/ledger/events?limit=1&offset=0",
      undefined,
      profile,
    );
    if (!head.ok || !head.data) {
      return NextResponse.json(
        { events: [], error: head.error ?? "Ledger event endpoint unavailable", profile },
        { status: head.status },
      );
    }
    const total = Number(head.data.total ?? head.data.count ?? 0);
    offset = Math.max(total - limit, 0);
  }
  if (!Number.isFinite(offset) || offset < 0) offset = 0;
  offset = Math.trunc(offset);

  const upstream = await fetchNetworkApiJson<LedgerPage | unknown[]>(
    "/v1/ledger/events?limit=" + limit + "&offset=" + offset,
    undefined,
    profile,
  );
  if (!upstream.ok || !upstream.data) {
    return NextResponse.json(
      { events: [], error: upstream.error ?? "Evechain node unavailable", profile },
      { status: upstream.status },
    );
  }

  if (Array.isArray(upstream.data)) {
    return NextResponse.json({
      events: upstream.data,
      count: upstream.data.length,
      total: upstream.data.length,
      offset,
      limit,
      has_more: false,
      next_offset: offset + upstream.data.length,
      profile,
    }, { headers: { "Cache-Control": "no-store, max-age=0" } });
  }

  const page = upstream.data as LedgerPage;
  return NextResponse.json({
    ...page,
    events: Array.isArray(page.events) ? page.events : [],
    profile,
  }, { headers: { "Cache-Control": "no-store, max-age=0" } });
}
