import { NextResponse } from "next/server";

export const runtime = "nodejs";
export const dynamic = "force-dynamic";

export async function POST() {
  return NextResponse.json(
    {
      error: "The public Evechain Explorer is read-only. Use an independent participant application or SDK to submit network operations.",
      code: "READ_ONLY_EXPLORER",
    },
    { status: 405, headers: { Allow: "GET" } },
  );
}
