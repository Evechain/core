import { NextResponse } from "next/server";
import { fetchNetworkApiJson } from "@/lib/server/network-proxy";

export const runtime = "nodejs";
export const dynamic = "force-dynamic";

export async function GET(
  _request: Request,
  context: { params: Promise<{ id: string }> },
) {
  const { id } = await context.params;
  const encoded = encodeURIComponent(id);
  const [economyRes, reportRes] = await Promise.all([
    fetchNetworkApiJson<Record<string, unknown>>(`/v1/deeco/${encoded}`),
    fetchNetworkApiJson<Record<string, unknown>>(`/v1/deeco/${encoded}/report`),
  ]);
  if (!economyRes.ok || !economyRes.data) {
    return NextResponse.json(
      { error: economyRes.error ?? `DeEco economy '${id}' not found` },
      { status: economyRes.status },
    );
  }
  return NextResponse.json({
    economy: economyRes.data,
    report: reportRes.ok ? reportRes.data : null,
    report_error: reportRes.ok ? null : reportRes.error ?? null,
  });
}
