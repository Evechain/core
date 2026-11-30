import { NextResponse } from "next/server";
import { postNetworkApiJson } from "@/lib/server/network-proxy";

export const runtime = "nodejs";
export const dynamic = "force-dynamic";

export async function POST(
  request: Request,
  context: { params: { entityId: string } },
) {
  const payload: unknown = await request.json().catch(() => null);
  if (!payload || typeof payload !== "object" || Array.isArray(payload)) {
    return NextResponse.json({ error: "A signed Web4 READ request is required" }, { status: 400 });
  }
  const result = await postNetworkApiJson(
    `/v1/web4/read/entities/${encodeURIComponent(context.params.entityId)}`,
    payload,
  );
  return NextResponse.json(
    result.data ?? { error: result.error ?? "Web4 API is unavailable" },
    { status: result.ok ? 200 : result.status },
  );
}
