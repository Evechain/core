import { NextResponse } from "next/server";
import {
  getConfiguredAdminToken,
  postNetworkApiJson,
  requireAdminToken,
} from "@/lib/server/kernel";

export const runtime = "nodejs";
export const dynamic = "force-dynamic";

export async function POST(request: Request) {
  const auth = requireAdminToken(request);
  if (!auth.ok) {
    return NextResponse.json({ error: auth.error }, { status: auth.status });
  }
  const body = (await request.json().catch(() => ({}))) as { multiaddr?: string };
  const multiaddr = typeof body.multiaddr === "string" ? body.multiaddr.trim() : "";
  if (!multiaddr) {
    return NextResponse.json({ error: "Peer multiaddr is required" }, { status: 400 });
  }
  const token = getConfiguredAdminToken();
  const upstream = await postNetworkApiJson(
    "/v1/nodes/connect",
    { multiaddr },
    token ? { "X-Admin-Token": token } : undefined,
  );
  return NextResponse.json(
    upstream.data ?? { error: upstream.error ?? "Peer connect rejected" },
    { status: upstream.ok ? 200 : upstream.status },
  );
}
