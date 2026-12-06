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
  const [programRes, statusRes] = await Promise.all([
    fetchNetworkApiJson<Record<string, unknown>>(`/v1/programs/${encoded}`),
    fetchNetworkApiJson<Record<string, unknown>>(`/v1/programs/${encoded}/status`),
  ]);
  if (!programRes.ok || !programRes.data) {
    return NextResponse.json(
      { error: programRes.error ?? `Program '${id}' not found` },
      { status: programRes.status },
    );
  }
  return NextResponse.json({
    program: programRes.data,
    lifecycle: statusRes.ok ? statusRes.data : null,
  });
}
