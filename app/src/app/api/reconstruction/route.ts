import { NextResponse } from "next/server";
import {
  parseExplorerNetworkProfile,
  postNetworkApiJson,
} from "@/lib/server/network-proxy";

export const runtime = "nodejs";
export const dynamic = "force-dynamic";

async function verify(entityKind: string, entityId: string, profile: "BETA" | "LIVE") {
  if (!entityKind || !entityId) {
    return NextResponse.json(
      { error: "Both entity_kind and entity_id are required" },
      { status: 400 },
    );
  }
  const upstream = await postNetworkApiJson(
    "/v1/reconstruction/verify",
    { entity_kind: entityKind, entity_id: entityId },
    undefined,
    profile,
  );
  return NextResponse.json(
    upstream.data ?? {
      error: upstream.error ?? "Reconstruction verification unavailable",
      verification_status: "UNAVAILABLE",
    },
    { status: upstream.ok ? 200 : upstream.status },
    );
}

export async function GET(request: Request) {
  const { searchParams } = new URL(request.url);
  const profile = parseExplorerNetworkProfile(searchParams.get("network"));
  const entityKind = (searchParams.get("entity_kind") ?? "").trim();
  const entityId = (searchParams.get("entity_id") ?? "").trim();
  return verify(entityKind, entityId, profile);
}
