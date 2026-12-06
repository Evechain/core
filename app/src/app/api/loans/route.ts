import { NextResponse } from "next/server";
import { fetchNetworkApiJson, postNetworkApiJson } from "@/lib/server/network-proxy";

export const runtime = "nodejs";
export const dynamic = "force-dynamic";

export async function GET() {
  const upstream = await fetchNetworkApiJson<Record<string, unknown>>("/v1/loans");
  if (!upstream.ok || !upstream.data) {
    return NextResponse.json(
      { loans: [], count: 0, error: upstream.error ?? "Rust node unreachable" },
      { status: upstream.status },
    );
  }
  return NextResponse.json(upstream.data);
}

export async function POST(request: Request) {
  const body = (await request.json().catch(() => ({}))) as Record<string, unknown>;
  if (!body.signature || !body.actor_pubkey || !body.operation) {
    return NextResponse.json(
      { error: "Signed Rust CreateLoan/ExecuteLoan envelope is required" },
      { status: 400 },
    );
  }
  const upstream = await postNetworkApiJson("/v1/loans", body);
  return NextResponse.json(
    upstream.data ?? { error: upstream.error ?? "Loan operation rejected" },
    { status: upstream.ok ? 200 : upstream.status },
  );
}
