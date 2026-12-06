"use client";

import { useState } from "react";
import { AlertOctagon, CheckCircle2, Scale, ShieldCheck } from "lucide-react";
import { formatTimestampMs, shortenHash } from "@/lib/format";
import { HashChip, VerificationTag } from "./StatusBadge";
import type {
  ConsensusSummaryDto,
  EquivocationEvidenceDto,
  NodeStatusDto,
  SignerNodeDto,
  SnapshotDto,
} from "@/lib/types";

interface ConsensusPanelProps {
  status: NodeStatusDto;
  consensusSummary: ConsensusSummaryDto | null;
  signers: SignerNodeDto[];
  certificates: SnapshotDto[];
  equivocations: EquivocationEvidenceDto[];
}

export function ConsensusPanel({
  status,
  consensusSummary,
  signers,
  certificates,
  equivocations,
}: ConsensusPanelProps) {
  const [selectedCert, setSelectedCert] = useState<SnapshotDto | null>(certificates[0] ?? null);

  const totalActiveWeight =
    consensusSummary?.total_active_weight ??
    signers.filter((s) => s.active).reduce((acc, s) => acc + s.weight, 0);
  const quorumBps = consensusSummary?.quorum_threshold_bps ?? status.quorum_threshold_bps ?? 6667;
  const requiredWeight =
    consensusSummary?.required_weight ??
    Math.ceil((totalActiveWeight * quorumBps) / 10_000);
  const thresholdPercent = (quorumBps / 100).toFixed(2);

  return (
    <div className="space-y-6">
      {/* Consensus Epoch / Round / Quorum Summary */}
      <div className="grid grid-cols-2 border border-slate-200 bg-white lg:grid-cols-5">
        <div className="border-b border-r border-slate-200 p-4 lg:border-b-0">
          <div className="text-[11px] font-medium uppercase tracking-wider text-slate-500">Height / Epoch</div>
          <div className="mt-1 font-mono text-xl font-semibold tabular-nums text-slate-900">
            {consensusSummary?.height ?? status.height ?? 0}
            <span className="ml-1.5 text-xs font-normal text-slate-400">
              ep {consensusSummary?.epoch ?? status.epoch ?? 0}
            </span>
          </div>
          <div className="mt-1 font-mono text-[11px] text-slate-500">
            round {consensusSummary?.current_round ?? status.current_round ?? 0}
          </div>
        </div>

        <div className="border-b border-slate-200 p-4 lg:border-b-0 lg:border-r">
          <div className="text-[11px] font-medium uppercase tracking-wider text-slate-500">Expected Proposer</div>
          <div className="mt-1 truncate font-mono text-sm font-semibold text-slate-900">
            {consensusSummary?.expected_proposer_signer_id ?? "—"}
          </div>
          <div className="mt-1 font-mono text-[11px] text-slate-500">
            {signers.filter((s) => s.active).length} active signers
          </div>
        </div>

        <div className="border-r border-slate-200 p-4">
          <div className="text-[11px] font-medium uppercase tracking-wider text-slate-500">BFT Supermajority</div>
          <div className="mt-1 font-mono text-xl font-semibold tabular-nums text-slate-900">
            {requiredWeight}
            <span className="ml-1 text-xs font-normal text-slate-400">/ {totalActiveWeight}</span>
          </div>
          <div className="mt-1 font-mono text-[11px] text-slate-500">
            {thresholdPercent}% ({quorumBps} bps)
          </div>
        </div>

        <div className="border-r border-slate-200 p-4">
          <div className="text-[11px] font-medium uppercase tracking-wider text-slate-500">Proposals / Supports</div>
          <div className="mt-1 font-mono text-xl font-semibold tabular-nums text-slate-900">
            {consensusSummary?.proposals_committed ?? 0}
            <span className="ml-1.5 text-xs font-normal text-slate-400">
              ({consensusSummary?.proposals_rejected ?? 0} rej)
            </span>
          </div>
          <div className="mt-1 font-mono text-[11px] text-slate-500">
            {consensusSummary?.supports_cast ?? 0} supports cast
          </div>
        </div>

        <div className="p-4">
          <div className="text-[11px] font-medium uppercase tracking-wider text-slate-500">Equivocation Store</div>
          <div
            className={`mt-1 font-mono text-xl font-semibold tabular-nums ${
              equivocations.length > 0 ? "text-red-700" : "text-emerald-700"
            }`}
          >
            {equivocations.length}
          </div>
          <div className="mt-1 font-mono text-[11px] text-slate-500">
            store {consensusSummary?.equivocation_store_ok ? "healthy" : "unverified"}
          </div>
        </div>
      </div>

      {/* Quorum Weight Distribution Bar */}
      <section className="border border-slate-200 bg-white p-5">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="flex items-center gap-2">
            <Scale className="h-4 w-4 text-blue-600" />
            <div>
              <h2 className="text-sm font-semibold text-slate-900">Signer Weight &amp; Quorum Threshold Math</h2>
              <p className="text-xs text-slate-500">
                Finality requires at least {requiredWeight} weight ({quorumBps} / 10,000 bps) of {totalActiveWeight} active weight
              </p>
            </div>
          </div>
          {consensusSummary?.signer_set_hash && (
            <div className="text-xs">
              <span className="mr-1.5 text-slate-500">Signer Set Hash:</span>
              <HashChip value={consensusSummary.signer_set_hash} head={10} tail={6} />
            </div>
          )}
        </div>

        <div className="mt-4">
          <div className="relative flex h-6 w-full overflow-hidden border border-slate-200 bg-slate-100">
            {signers.map((s, idx) => {
              const pct = totalActiveWeight > 0 ? (s.weight / totalActiveWeight) * 100 : 0;
              const palette = [
                "bg-slate-900",
                "bg-blue-600",
                "bg-emerald-600",
                "bg-indigo-600",
                "bg-cyan-700",
                "bg-slate-600",
              ];
              const color = s.active ? palette[idx % palette.length] : "bg-slate-300";
              return (
                <div
                  key={s.node_id}
                  style={{ width: `${Math.max(pct, 2)}%` }}
                  title={`${s.label}: weight ${s.weight} (${pct.toFixed(1)}%)`}
                  className={`flex items-center justify-center border-r border-white/30 font-mono text-[10px] font-medium text-white ${color}`}
                >
                  {pct >= 12 ? `${shortenHash(s.label, 6, 0)} (${pct.toFixed(0)}%)` : ""}
                </div>
              );
            })}
            {totalActiveWeight > 0 && (
              <div
                style={{ left: `${Math.min(100, (quorumBps / 10_000) * 100)}%` }}
                className="absolute inset-y-0 w-0.5 bg-amber-400"
                title={`Quorum threshold: ${thresholdPercent}%`}
              />
            )}
          </div>
          <div className="mt-1.5 flex items-center justify-between font-mono text-[11px] text-slate-500">
            <span>0 weight</span>
            <span>Quorum threshold line at {thresholdPercent}% ({requiredWeight} weight)</span>
            <span>{totalActiveWeight} total</span>
          </div>
        </div>
      </section>

      <div className="grid grid-cols-1 gap-6 xl:grid-cols-3">
        {/* Signers + Quorum Certificates */}
        <div className="space-y-6 xl:col-span-2">
          <section className="border border-slate-200 bg-white">
            <div className="border-b border-slate-200 px-5 py-3.5">
              <h2 className="text-sm font-semibold text-slate-900">
                Consensus Signer Set ({signers.length})
              </h2>
            </div>
            <div className="overflow-x-auto">
              <table className="w-full border-collapse text-left text-xs">
                <thead>
                  <tr className="border-b border-slate-200 bg-slate-50 text-[11px] font-medium uppercase tracking-wider text-slate-500">
                    <th className="px-5 py-2.5">Signer ID</th>
                    <th className="px-4 py-2.5">Ed25519 Pubkey</th>
                    <th className="px-4 py-2.5 text-right">Weight</th>
                    <th className="px-4 py-2.5 text-right">Share</th>
                    <th className="px-5 py-2.5 text-right">State</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-slate-100">
                  {signers.length === 0 ? (
                    <tr>
                      <td colSpan={5} className="px-5 py-6 text-center text-slate-500">
                        No consensus signers reported.
                      </td>
                    </tr>
                  ) : (
                    signers.map((s) => {
                      const share = totalActiveWeight > 0 ? ((s.weight / totalActiveWeight) * 100).toFixed(1) : "0.0";
                      return (
                        <tr key={s.node_id} className="hover:bg-slate-50">
                          <td className="px-5 py-3 font-mono font-semibold text-slate-900">
                            {s.label}
                            {consensusSummary?.expected_proposer_signer_id === s.node_id && (
                              <span className="ml-2 font-normal text-blue-700">· proposer</span>
                            )}
                          </td>
                          <td className="px-4 py-3">
                            <HashChip value={s.public_key_hex} head={10} tail={6} />
                          </td>
                          <td className="px-4 py-3 text-right font-mono tabular-nums text-slate-800">{s.weight}</td>
                          <td className="px-4 py-3 text-right font-mono tabular-nums text-slate-600">{share}%</td>
                          <td className="px-5 py-3 text-right">
                            <VerificationTag status={s.active ? "ACTIVE" : "OFFLINE"} />
                          </td>
                        </tr>
                      );
                    })
                  )}
                </tbody>
              </table>
            </div>
          </section>

          <section className="border border-slate-200 bg-white">
            <div className="border-b border-slate-200 px-5 py-3.5">
              <h2 className="text-sm font-semibold text-slate-900">
                Quorum Certificates ({certificates.length})
              </h2>
            </div>
            <div className="overflow-x-auto">
              <table className="w-full border-collapse text-left text-xs">
                <thead>
                  <tr className="border-b border-slate-200 bg-slate-50 text-[11px] font-medium uppercase tracking-wider text-slate-500">
                    <th className="px-5 py-2.5">Certificate ID</th>
                    <th className="px-4 py-2.5">Height</th>
                    <th className="px-4 py-2.5">Supports Weight</th>
                    <th className="px-4 py-2.5">Verification</th>
                    <th className="px-5 py-2.5 text-right">Finalized</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-slate-100">
                  {certificates.length === 0 ? (
                    <tr>
                      <td colSpan={5} className="px-5 py-6 text-center text-slate-500">
                        No finality quorum certificates committed yet.
                      </td>
                    </tr>
                  ) : (
                    [...certificates].reverse().map((c) => (
                      <tr
                        key={c.snapshot_id}
                        onClick={() => setSelectedCert(c)}
                        className={`cursor-pointer hover:bg-blue-50/50 ${
                          selectedCert?.snapshot_id === c.snapshot_id ? "bg-blue-50/40" : ""
                        }`}
                      >
                        <td className="px-5 py-3 font-mono font-semibold text-slate-900">
                          {shortenHash(c.snapshot_id, 12, 6)}
                        </td>
                        <td className="px-4 py-3 font-mono tabular-nums text-slate-700">
                          h={c.logical_clock} {c.epoch != null ? `· ep=${c.epoch}` : ""}
                        </td>
                        <td className="px-4 py-3 font-mono tabular-nums text-slate-700">
                          {c.approving_weight != null && c.total_weight != null
                            ? `${c.approving_weight} / ${c.total_weight}`
                            : `${c.supports?.length ?? 0} signers`}
                        </td>
                        <td className="px-4 py-3">
                          <VerificationTag status={c.verification_status} />
                        </td>
                        <td className="px-5 py-3 text-right font-mono tabular-nums text-slate-500">
                          {formatTimestampMs(c.created_at)}
                        </td>
                      </tr>
                    ))
                  )}
                </tbody>
              </table>
            </div>
          </section>
        </div>

        {/* Certificate Detail & Equivocation Evidence */}
        <div className="space-y-6">
          <section className="border border-slate-200 bg-white">
            <div className="flex items-center justify-between border-b border-slate-200 px-5 py-3.5">
              <div className="flex items-center gap-2">
                <ShieldCheck className="h-4 w-4 text-emerald-600" />
                <h2 className="text-sm font-semibold text-slate-900">Certificate Inspector</h2>
              </div>
              {selectedCert && <VerificationTag status={selectedCert.verification_status} />}
            </div>
            {selectedCert ? (
              <div className="space-y-3 p-5 text-xs">
                <div className="divide-y divide-slate-100 border border-slate-200">
                  <div className="flex items-center justify-between px-3 py-2">
                    <span className="text-slate-500">Certificate ID</span>
                    <HashChip value={selectedCert.snapshot_id} head={10} tail={6} />
                  </div>
                  <div className="flex items-center justify-between px-3 py-2">
                    <span className="text-slate-500">Proposal Digest</span>
                    <HashChip value={selectedCert.proposal_digest} head={10} tail={6} />
                  </div>
                  <div className="flex items-center justify-between px-3 py-2">
                    <span className="text-slate-500">Post State Root</span>
                    <HashChip value={selectedCert.state_root.root_hash} head={10} tail={6} />
                  </div>
                  <div className="flex items-center justify-between px-3 py-2">
                    <span className="text-slate-500">Events Covered</span>
                    <span className="font-mono text-slate-900">{selectedCert.dag_heads.length}</span>
                  </div>
                </div>
                {selectedCert.verification_reason && (
                  <div className="border border-amber-200 bg-amber-50 p-2.5 text-amber-900">
                    {selectedCert.verification_reason}
                  </div>
                )}
                <div>
                  <div className="mb-1.5 text-[11px] font-medium uppercase tracking-wider text-slate-500">
                    Signer Supports ({selectedCert.supports?.length ?? 0})
                  </div>
                  {selectedCert.supports && selectedCert.supports.length > 0 ? (
                    <div className="max-h-48 space-y-1 overflow-auto border border-slate-200 bg-slate-50 p-2 font-mono text-[11px]">
                      {selectedCert.supports.map((sup, i) => (
                        <div key={i} className="flex items-center justify-between border-b border-slate-200/70 pb-1 last:border-b-0 last:pb-0">
                          <span className="text-slate-900">{sup.signer_id}</span>
                          <span className="text-slate-500">w={sup.weight ?? "?"}</span>
                        </div>
                      ))}
                    </div>
                  ) : (
                    <div className="text-slate-400">No individual support signatures attached in summary.</div>
                  )}
                </div>
              </div>
            ) : (
              <div className="p-5 text-xs text-slate-500">Select a certificate to inspect quorum signatures.</div>
            )}
          </section>

          <section className="border border-slate-200 bg-white">
            <div className="flex items-center gap-2 border-b border-slate-200 px-5 py-3.5">
              {equivocations.length > 0 ? (
                <AlertOctagon className="h-4 w-4 text-red-600" />
              ) : (
                <CheckCircle2 className="h-4 w-4 text-emerald-600" />
              )}
              <h2 className="text-sm font-semibold text-slate-900">Equivocation Evidence</h2>
            </div>
            <div className="p-5 text-xs">
              {equivocations.length === 0 ? (
                <div className="text-slate-600">
                  Zero double-sign or conflicting-proposal incidents recorded in the consensus store.
                </div>
              ) : (
                <div className="space-y-3">
                  {equivocations.map((eq, idx) => (
                    <div key={idx} className="border border-red-200 bg-red-50 p-3 font-mono text-[11px] text-red-950">
                      <div className="font-semibold">Signer {eq.signer_id} · h={eq.height ?? "?"} r={eq.round ?? "?"}</div>
                      {eq.reason && <div className="mt-1">{eq.reason}</div>}
                      {eq.first_digest && <div className="mt-1">Digest A: {shortenHash(eq.first_digest, 12, 8)}</div>}
                      {eq.second_digest && <div>Digest B: {shortenHash(eq.second_digest, 12, 8)}</div>}
                    </div>
                  ))}
                </div>
              )}
            </div>
          </section>
        </div>
      </div>
    </div>
  );
}
