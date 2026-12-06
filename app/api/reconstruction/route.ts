import { NextResponse } from "next/server";
import { postNetworkApiJson } from "@/lib/server/network-proxy";

export const runtime = "nodejs";
export const dynamic = "force-dynamic";

export async function POST(request: Request) {
  const body = (await request.json().catch(() => ({}))) as {
    entity_kind?: string;
    entity_id?: string;
  };
  const entityKind = typeof body.entity_kind === "string" ? body.entity_kind.trim() : "";
  const entityId = typeof body.entity_id === "string" ? body.entity_id.trim() : "";
  if (!entityKind || !entityId) {
    return NextResponse.json(
      { error: "Both entity_kind and entity_id are required for deterministic reconstruction" },
      { status: 400 },
    );
  }
  const upstream = await postNetworkApiJson("/v1/reconstruction/verify", {
    entity_kind: entityKind,
    entity_id: entityId,
  });
  return NextResponse.json(
    upstream.data ?? { error: upstream.error ?? "Reconstruction verification unavailable" },
    { status: upstream.ok ? 200 : upstream.status },
  );
}
