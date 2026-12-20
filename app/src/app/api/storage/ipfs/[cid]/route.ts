import { NextResponse } from "next/server";
import {
  fetchNetworkApiBytes,
  parseExplorerNetworkProfile,
} from "@/lib/server/network-proxy";

export const runtime = "nodejs";
export const dynamic = "force-dynamic";

export async function GET(
  request: Request,
  context: { params: Promise<{ cid: string }> },
) {
  const { cid } = await context.params;
  if (!/^b[a-z2-7]{31,127}$/.test(cid)) {
    return NextResponse.json(
      { error: "Expected a CIDv1 base32 content identifier", code: "IPFS_CID_INVALID" },
      { status: 400 },
    );
  }
  const { searchParams } = new URL(request.url);
  const profile = parseExplorerNetworkProfile(searchParams.get("network"));
  const upstream = await fetchNetworkApiBytes(
    "/v1/storage/ipfs/" + encodeURIComponent(cid),
    profile,
  );
  if (!upstream.ok || !upstream.bytes) {
    return NextResponse.json(
      { error: upstream.error ?? "IPFS content is unavailable" },
      { status: upstream.status || 503 },
    );
  }
  return new Response(Buffer.from(upstream.bytes), {
    status: 200,
    headers: {
      "Content-Type": "application/octet-stream",
      "Cache-Control": "public, max-age=31536000, immutable",
      "X-Content-Type-Options": "nosniff",
    },
  });
}
