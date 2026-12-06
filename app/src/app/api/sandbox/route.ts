import { NextResponse } from "next/server";


export const runtime = "nodejs";
export const dynamic = "force-dynamic";

export async function GET() {
  return NextResponse.json({ mode: "read-only", capability: "inspect public program records", submission_enabled: false });
}
