"use client";

import { useState } from "react";
import { Check, Copy } from "lucide-react";
import { shortenHash } from "@/lib/format";
import type { VerificationStatus } from "@/lib/types";

export function VerificationTag({ status }: { status?: VerificationStatus | string | null }) {
  const norm = String(status ?? "UNVERIFIED").toUpperCase();
  const styles =
    norm === "VERIFIED" || norm === "FINALIZED" || norm === "COMMITTED" || norm === "ACTIVE"
      ? "border-emerald-200 bg-emerald-50 text-emerald-800"
      : norm === "INVALID" || norm === "REJECTED" || norm === "REVOKED" || norm === "FROZEN"
        ? "border-red-200 bg-red-50 text-red-800"
        : norm === "UNAVAILABLE" || norm === "OFFLINE"
          ? "border-slate-200 bg-slate-100 text-slate-600"
          : "border-amber-200 bg-amber-50 text-amber-800";

  return (
    <span
      className={`inline-flex items-center border px-1.5 py-0.5 font-mono text-[10px] font-semibold uppercase tracking-wider ${styles}`}
    >
      {norm}
    </span>
  );
}

export function HashChip({
  value,
  head = 10,
  tail = 6,
  full = false,
  onClick,
}: {
  value: string | null | undefined;
  head?: number;
  tail?: number;
  full?: boolean;
  onClick?: () => void;
}) {
  const [copied, setCopied] = useState(false);

  if (!value) {
    return <span className="font-mono text-xs text-slate-400">—</span>;
  }

  async function handleCopy() {
    if (!value) return;
    try {
      await navigator.clipboard?.writeText(value);
      setCopied(true);
      setTimeout(() => setCopied(false), 1400);
    } catch {
      // Clipboard unavailable in restricted context
    }
  }

  return (
    <span className="inline-flex items-center gap-1.5 font-mono text-xs text-slate-800">
      {onClick ? (
        <button
          type="button"
          onClick={onClick}
          title={value}
          className="text-left text-blue-700 underline-offset-2 hover:underline"
        >
          {full ? value : shortenHash(value, head, tail)}
        </button>
      ) : (
        <code title={value} className={full ? "break-all" : ""}>
          {full ? value : shortenHash(value, head, tail)}
        </code>
      )}
      <button
        type="button"
        onClick={() => void handleCopy()}
        title="Copy full identifier"
        aria-label="Copy identifier"
        className="inline-flex h-5 w-5 shrink-0 items-center justify-center border border-slate-200 bg-white text-slate-500 hover:bg-slate-50 hover:text-slate-900"
      >
        {copied ? <Check className="h-3 w-3 text-emerald-600" /> : <Copy className="h-3 w-3" />}
      </button>
    </span>
  );
}
