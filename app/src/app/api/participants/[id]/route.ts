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
  const [participantRes, scopeRes] = await Promise.all([
    fetchNetworkApiJson<Record<string, unknown>>(`/v1/participants/${encoded}`),
    fetchNetworkApiJson<Record<string, unknown>>(`/v1/participants/${encoded}/scope`),
  ]);
  if (!participantRes.ok || !participantRes.data) {
    return NextResponse.json(
      { error: participantRes.error ?? `Participant '${id}' not found` },
      { status: participantRes.status },
    );
  }
  return NextResponse.json({
    participant: participantRes.data,
    scope: scopeRes.ok ? scopeRes.data : null,
  });
}
