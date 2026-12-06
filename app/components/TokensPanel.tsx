"use client";

import { useCallback, useEffect, useState, type FormEvent } from "react";
import { ArrowRightLeft, BarChart3, Flame, Plus, RefreshCw } from "lucide-react";
import {
  deriveTransferScopeClient,
  formatTimestampMs,
  formatTokenUnitsClient,
  parseDecimalToAtomic,
  previewDrainClient,
  resolveScopeDrainBps,
  shortenHash,
} from "@/lib/format";
import { signTransactionEnvelopeClient } from "@/lib/client-crypto";
import { HashChip, VerificationTag } from "./StatusBadge";
import type {
  BrowserSignerKey,
  DeEcoEconomyDto,
  DeEcoMacroReportDto,
  DrainPolicyDto,
  DrainRewardDto,
  TokenDto,
  WalletDto,
} from "@/lib/types";

interface TokensPanelProps {
  networkId: string;
  tokens: TokenDto[];
  wallets: WalletDto[];
  rewards: DrainRewardDto[];
  drainPolicy?: DrainPolicyDto | null;
  focusId?: string | null;
  signerKeys: Record<string, BrowserSignerKey>;
  activeSignerId: string | null;
  onOpenWallets: () => void;
  onRefresh: () => Promise<void>;
  onNotify: (kind: "success" | "error", msg: string) => void;
}

type OpMode = "transfer" | "burn" | "create";

export function TokensPanel({
  networkId,
  tokens,
  wallets,
  rewards,
  drainPolicy,
  focusId,
  signerKeys,
  activeSignerId,
  onOpenWallets,
  onRefresh,
  onNotify,
}: TokensPanelProps) {
  const [mode, setMode] = useState<OpMode>("transfer");
  const [selectedTokenId, setSelectedTokenId] = useState(tokens[0]?.token_id ?? "");
  const [submitting, setSubmitting] = useState(false);

  const [fromWallet, setFromWallet] = useState(wallets[0]?.wallet_id ?? "");
  const [toWallet, setToWallet] = useState(wallets[1]?.wallet_id ?? wallets[0]?.wallet_id ?? "");
  const [amountInput, setAmountInput] = useState("100");
  const [useAtomicUnits, setUseAtomicUnits] = useState(false);

  const [newTokenName, setNewTokenName] = useState("");
  const [newTokenSymbol, setNewTokenSymbol] = useState("");
  const [newTokenWallet, setNewTokenWallet] = useState(wallets[0]?.wallet_id ?? "");
  const [newTokenInitialSupply, setNewTokenInitialSupply] = useState("1000000");
  const [newTokenMaxSupply, setNewTokenMaxSupply] = useState("10000000");
  const [newTokenPolicy, setNewTokenPolicy] = useState("Bounded vector token");
  const [newTokenDrainBps, setNewTokenDrainBps] = useState("100");
  const [ghostToken, setGhostToken] = useState(false);

  // DeEco Macro-Economy state
  const [economies, setEconomies] = useState<DeEcoEconomyDto[]>([]);
  const [selectedEconomyId, setSelectedEconomyId] = useState<string>("");
  const [macroReport, setMacroReport] = useState<DeEcoMacroReportDto | null>(null);
  const [deecoStatus, setDeecoStatus] = useState<string | null>(null);
  const [loadingDeeco, setLoadingDeeco] = useState(false);

  useEffect(() => {
    if (focusId && tokens.some((t) => t.token_id === focusId)) {
      setSelectedTokenId(focusId);
    }
  }, [focusId, tokens]);

  const loadDeeco = useCallback(async () => {
    setLoadingDeeco(true);
    setDeecoStatus(null);
    try {
      const res = await fetch("/api/deeco", { cache: "no-store" });
      const data = (await res.json()) as { economies?: DeEcoEconomyDto[]; error?: string };
      if (!res.ok) {
        setEconomies([]);
        setDeecoStatus(data.error ?? "DeEco endpoint unavailable");
        return;
      }
      const list = data.economies ?? [];
      setEconomies(list);
      if (list.length > 0 && !selectedEconomyId) {
        setSelectedEconomyId(list[0].economy_id);
      }
    } catch (err) {
      setEconomies([]);
      setDeecoStatus(err instanceof Error ? err.message : "Failed to load DeEco economies");
    } finally {
      setLoadingDeeco(false);
    }
  }, [selectedEconomyId]);

  useEffect(() => {
    void loadDeeco();
  }, [loadDeeco]);

  useEffect(() => {
    if (!selectedEconomyId) {
      setMacroReport(null);
      return;
    }
    let cancelled = false;
    async function loadReport(economyId: string) {
      try {
        const res = await fetch(`/api/deeco/${encodeURIComponent(economyId)}`, { cache: "no-store" });
        if (!res.ok || cancelled) return;
        const data = (await res.json()) as { macro_report?: DeEcoMacroReportDto | null };
        if (!cancelled) {
          setMacroReport(data.macro_report ?? null);
        }
      } catch {
        if (!cancelled) setMacroReport(null);
      }
    }
    void loadReport(selectedEconomyId);
    return () => {
      cancelled = true;
    };
  }, [selectedEconomyId]);

  const activeToken =
    tokens.find((t) => t.token_id === selectedTokenId) ?? tokens[0] ?? null;

  const activeSigner = activeSignerId ? signerKeys[activeSignerId] : null;
  const fromWalletObj =
    wallets.find((w) => w.wallet_id === (fromWallet || activeSigner?.wallet_id)) ?? null;
  const toWalletObj = wallets.find((w) => w.wallet_id === toWallet) ?? null;
  const transferScope = deriveTransferScopeClient(fromWalletObj, toWalletObj);
  const authRatio = fromWalletObj?.auth_ratio ?? null;
  const effectivePolicy = drainPolicy ?? activeToken?.drain_policy ?? null;
  const baseDrainBps = resolveScopeDrainBps(effectivePolicy, transferScope);

  const drainPreview =
    activeToken && amountInput && baseDrainBps !== null
      ? (() => {
          try {
            const atomic = useAtomicUnits
              ? amountInput
              : parseDecimalToAtomic(amountInput, activeToken.decimals);
            return previewDrainClient(atomic, baseDrainBps, authRatio, 700);
          } catch {
            return null;
          }
        })()
      : null;

  async function handleSubmit(e: FormEvent) {
    e.preventDefault();
    if (!activeSigner) {
      onNotify("error", "No active signer wallet unlocked. Unlock or create one in Wallets.");
      onOpenWallets();
      return;
    }

    setSubmitting(true);
    try {
      const requestId = `tok_${mode}_${Date.now()}`;
      const nonce = Date.now();
      const timestampMs = Date.now();

      if (mode === "create") {
        const drainBps = Number(newTokenDrainBps);
        const envelope = await signTransactionEnvelopeClient({
          privateKeyHex: activeSigner.private_key_hex,
          actorPubkey: activeSigner.public_key_hex,
          networkId,
          requestId,
          nonce,
          timestampMs,
          operation: {
            op: "CreateToken",
            payload: {
              wallet_id: ghostToken ? "" : newTokenWallet,
              name: newTokenName.trim(),
              symbol: newTokenSymbol.trim().toUpperCase(),
              initial_supply: Number(newTokenInitialSupply),
              max_supply: Number(newTokenMaxSupply),
              unlimited_supply: false,
              auth_ratio_au: 1000,
              energy: 0,
              drain_bps: Number.isFinite(drainBps) ? drainBps : 100,
              purpose: newTokenPolicy.trim() || "Bounded vector token",
              external_monetary_value: "0",
              ghost: ghostToken,
            },
          },
        });

        const res = await fetch("/api/tokens", {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify(envelope),
        });
        const data = (await res.json()) as { entity_id?: string; error?: string };
        if (!res.ok) {
          onNotify("error", data.error ?? "CreateToken rejected");
          return;
        }
        setNewTokenName("");
        setNewTokenSymbol("");
        await onRefresh();
        onNotify("success", `Issued token (${data.entity_id ?? "ok"})`);
        return;
      }

      if (!activeToken) {
        onNotify("error", "Select a token first");
        return;
      }

      const atomic = useAtomicUnits
        ? amountInput.trim()
        : parseDecimalToAtomic(amountInput, activeToken.decimals);
      const sourceWalletId = fromWallet || activeSigner.wallet_id;

      if (mode === "transfer") {
        const envelope = await signTransactionEnvelopeClient({
          privateKeyHex: activeSigner.private_key_hex,
          actorPubkey: activeSigner.public_key_hex,
          networkId,
          requestId,
          nonce,
          timestampMs,
          operation: {
            op: "TransferToken",
            payload: {
              token_id: activeToken.token_id,
              from_wallet_id: sourceWalletId,
              to_wallet_id: toWallet,
              amount: Number(atomic),
              cosignatures: [],
            },
          },
        });

        const res = await fetch("/api/tokens/transfer", {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify(envelope),
        });
        const data = (await res.json()) as { error?: string };
        if (!res.ok) {
          onNotify("error", data.error ?? "Transfer failed");
          return;
        }
        await onRefresh();
        onNotify("success", "Signed TransferToken committed");
      } else if (mode === "burn") {
        const envelope = await signTransactionEnvelopeClient({
          privateKeyHex: activeSigner.private_key_hex,
          actorPubkey: activeSigner.public_key_hex,
          networkId,
          requestId,
          nonce,
          timestampMs,
          operation: {
            op: "DrainToken",
            payload: {
              token_id: activeToken.token_id,
              wallet_id: sourceWalletId,
              amount: Number(atomic),
            },
          },
        });

        const res = await fetch("/api/tokens/burn", {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify(envelope),
        });
        const data = (await res.json()) as { error?: string };
        if (!res.ok) {
          onNotify("error", data.error ?? "DrainToken failed");
          return;
        }
        await onRefresh();
        onNotify("success", "Signed DrainToken committed");
      }
    } catch (err) {
      onNotify("error", err instanceof Error ? err.message : "Operation failed");
    } finally {
      setSubmitting(false);
    }
  }

  const walletMap = new Map(wallets.map((w) => [w.wallet_id, w]));
  const selectedEconomy = economies.find((e) => e.economy_id === selectedEconomyId) ?? economies[0] ?? null;

  const supplyBuckets = activeToken
    ? [
        {
          label: "Wallets",
          raw: Number(activeToken.conservation.wallet_balances_total ?? 0),
          display: activeToken.conservation.wallet_balances_total ?? "0",
          color: "bg-blue-600",
        },
        {
          label: "Escrow",
          raw: Number(activeToken.conservation.escrow_balances_total ?? 0),
          display: activeToken.conservation.escrow_balances_total ?? "0",
          color: "bg-indigo-500",
        },
        {
          label: "Collateral",
          raw: Number(activeToken.conservation.locked_collateral_total ?? 0),
          display: activeToken.conservation.locked_collateral_total ?? "0",
          color: "bg-emerald-600",
        },
        {
          label: "Reserve",
          raw: Number(activeToken.conservation.reserve_balances_total ?? 0),
          display: activeToken.conservation.reserve_balances_total ?? "0",
          color: "bg-teal-600",
        },
        {
          label: "Ghost Custody",
          raw: Number(activeToken.conservation.ghost_custody_balances_total ?? 0),
          display: activeToken.conservation.ghost_custody_balances_total ?? "0",
          color: "bg-purple-600",
        },
        {
          label: "Unknown Bucket",
          raw: Number(activeToken.conservation.unknown_account_balances_total ?? 0),
          display: activeToken.conservation.unknown_account_balances_total ?? "0",
          color: "bg-red-600",
        },
      ]
    : [];
  const totalBucketSum = supplyBuckets.reduce((acc, b) => acc + Math.max(0, b.raw), 0);

  return (
    <div className="grid grid-cols-1 gap-6 xl:grid-cols-3">
      <div className="space-y-6 xl:col-span-2">
        <section className="border border-slate-200 bg-white">
          <div className="border-b border-slate-200 px-5 py-3.5">
            <h2 className="text-sm font-semibold text-slate-900">Vector Token Definitions</h2>
            <p className="text-xs text-slate-500">
              Strict conservation accounting across wallet, escrow, loan collateral, and ghost custody accounts
            </p>
          </div>
          <div className="overflow-x-auto">
            <table className="w-full border-collapse text-left text-xs">
              <thead>
                <tr className="border-b border-slate-200 bg-slate-50 text-[11px] font-medium uppercase tracking-wider text-slate-500">
                  <th className="px-5 py-2.5">Token</th>
                  <th className="px-4 py-2.5">Token ID</th>
                  <th className="px-4 py-2.5 text-right">Circulating</th>
                  <th className="px-4 py-2.5 text-right">Burned / Fees</th>
                  <th className="px-5 py-2.5 text-right">Conservation</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-slate-100">
                {tokens.map((tok) => {
                  const isSelected = activeToken?.token_id === tok.token_id;
                  return (
                    <tr
                      key={tok.token_id}
                      onClick={() => setSelectedTokenId(tok.token_id)}
                      className={`cursor-pointer transition-colors ${
                        isSelected ? "bg-blue-50/60" : "hover:bg-slate-50"
                      }`}
                    >
                      <td className="px-5 py-3">
                        <div className="font-semibold text-slate-900">
                          {tok.name} ({tok.symbol}) {tok.ghost ? "· GHOST" : ""}
                        </div>
                        <div className="font-mono text-[11px] text-slate-500">
                          {tok.decimals} decimals ·{" "}
                          {tok.drain_bps != null
                            ? `token policy=${tok.drain_bps} bps`
                            : "scope drain=UNCONFIGURED"}
                        </div>
                      </td>
                      <td className="px-4 py-3 font-mono text-slate-700">{tok.token_id}</td>
                      <td className="px-4 py-3 text-right font-mono font-semibold tabular-nums text-slate-900">
                        {formatTokenUnitsClient(tok.total_supply, tok.decimals)}
                      </td>
                      <td className="px-4 py-3 text-right font-mono tabular-nums text-slate-600">
                        {formatTokenUnitsClient(tok.burned_supply, tok.decimals)} /{" "}
                        {formatTokenUnitsClient(tok.drained_fees_collected ?? "0", tok.decimals)}
                      </td>
                      <td className="px-5 py-3 text-right">
                        <VerificationTag status={tok.conservation.verification_status} />
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        </section>

        {/* Supply Conservation & 3D Vector Balance Breakdown */}
        {activeToken && (
          <section className="border border-slate-200 bg-white">
            <div className="flex flex-wrap items-center justify-between gap-2 border-b border-slate-200 px-5 py-3.5">
              <div>
                <h3 className="text-sm font-semibold text-slate-900">
                  Supply Conservation &amp; 3D Vector Ledger · {activeToken.symbol}
                </h3>
                <p className="text-xs text-slate-500">
                  Balances are 3D vectors [token, auth_ratio_au, energy]; only dim 0 transfers across wallets
                </p>
              </div>
              <VerificationTag status={activeToken.conservation.verification_status} />
            </div>

            <div className="space-y-4 p-5 text-xs">
              <div>
                <div className="mb-1.5 flex items-center justify-between font-mono text-[11px]">
                  <span className="text-slate-600">
                    Sum of Account Balances: {formatTokenUnitsClient(activeToken.conservation.sum_of_balances, activeToken.decimals)} {activeToken.symbol}
                  </span>
                  <span className="text-slate-500">
                    Burned (permanent supply reduction): {formatTokenUnitsClient(activeToken.burned_supply, activeToken.decimals)} · Drained Fees (redistributed): {formatTokenUnitsClient(activeToken.drained_fees_collected ?? "0", activeToken.decimals)}
                  </span>
                </div>
                <div className="flex h-3 w-full overflow-hidden border border-slate-200 bg-slate-100">
                  {totalBucketSum > 0 &&
                    supplyBuckets
                      .filter((b) => b.raw > 0)
                      .map((b) => (
                        <div
                          key={b.label}
                          title={`${b.label}: ${b.display}`}
                          className={`h-full ${b.color}`}
                          style={{ width: `${Math.max(2, (b.raw / totalBucketSum) * 100)}%` }}
                        />
                      ))}
                </div>
                <div className="mt-2 grid grid-cols-2 gap-2 font-mono text-[11px] sm:grid-cols-3 lg:grid-cols-6">
                  {supplyBuckets.map((b) => (
                    <div key={b.label} className="border border-slate-200 bg-slate-50 p-2">
                      <div className="flex items-center gap-1.5 text-[10px] text-slate-500">
                        <span className={`inline-block h-2 w-2 ${b.color}`} />
                        <span>{b.label}</span>
                      </div>
                      <div className="mt-0.5 font-semibold tabular-nums text-slate-900">
                        {formatTokenUnitsClient(b.display, activeToken.decimals)}
                      </div>
                    </div>
                  ))}
                </div>
              </div>

              {activeToken.balances.length > 0 && (
                <div className="max-h-56 overflow-auto border border-slate-200">
                  <table className="w-full border-collapse text-left text-xs">
                    <thead className="sticky top-0 bg-slate-50">
                      <tr className="border-b border-slate-200 text-[11px] font-medium uppercase tracking-wider text-slate-500">
                        <th className="px-4 py-2">Account / Wallet</th>
                        <th className="px-4 py-2 text-right">Dim 0: Token</th>
                        <th className="px-4 py-2 text-right">Dim 1: Auth AU</th>
                        <th className="px-4 py-2 text-right">Dim 2: Energy</th>
                      </tr>
                    </thead>
                    <tbody className="divide-y divide-slate-100 font-mono">
                      {activeToken.balances.map((bal) => {
                        const wlt = walletMap.get(bal.wallet_id);
                        return (
                          <tr key={`${bal.wallet_id}-${bal.version}`} className="hover:bg-slate-50">
                            <td className="px-4 py-2 text-slate-800">
                              {wlt ? `${wlt.label} (${shortenHash(bal.wallet_id, 8, 4)})` : bal.wallet_id}
                            </td>
                            <td className="px-4 py-2 text-right font-semibold tabular-nums text-slate-900">
                              {bal.vector?.token ?? bal.balance}
                            </td>
                            <td className="px-4 py-2 text-right tabular-nums text-slate-600">
                              {bal.vector?.auth_ratio_au ?? "—"}
                            </td>
                            <td className="px-4 py-2 text-right tabular-nums text-slate-600">
                              {bal.vector?.energy ?? "0"}
                            </td>
                          </tr>
                        );
                      })}
                    </tbody>
                  </table>
                </div>
              )}
            </div>
          </section>
        )}

        {/* Drain Fee Reward Ledger */}
        {activeToken && (
          <section className="border border-slate-200 bg-white">
            <div className="border-b border-slate-200 px-5 py-3.5">
              <h3 className="text-sm font-semibold text-slate-900">
                Drain Fee Reward Ledger &amp; Split
              </h3>
              <p className="text-xs text-slate-500">
                Fees split across hierarchical creators and active signers
              </p>
            </div>
            {rewards.length === 0 ? (
              <div className="px-5 py-6 text-xs text-slate-500">
                No transfer drain reward records attached to current explorer snapshot.
              </div>
            ) : (
              <div className="max-h-56 overflow-auto">
                <table className="w-full border-collapse text-left text-xs">
                  <thead className="sticky top-0 bg-slate-50">
                    <tr className="border-b border-slate-200 text-[11px] font-medium uppercase tracking-wider text-slate-500">
                      <th className="px-5 py-2">Role</th>
                      <th className="px-4 py-2">Beneficiary Wallet</th>
                      <th className="px-4 py-2 text-right">Reward Amount</th>
                      <th className="px-5 py-2 text-right">Timestamp</th>
                    </tr>
                  </thead>
                  <tbody className="divide-y divide-slate-100">
                    {rewards.slice(0, 15).map((r) => {
                      const wlt = walletMap.get(r.wallet_id);
                      return (
                        <tr key={r.reward_id} className="hover:bg-slate-50">
                          <td className="px-5 py-2.5 font-mono font-medium text-emerald-800">
                            {r.beneficiary_role}
                          </td>
                          <td className="px-4 py-2.5 font-mono text-slate-700">
                            {wlt ? wlt.label : shortenHash(r.wallet_id, 10, 6)}
                          </td>
                          <td className="px-4 py-2.5 text-right font-mono font-semibold tabular-nums text-slate-900">
                            +{r.amount} units
                          </td>
                          <td className="px-5 py-2.5 text-right font-mono tabular-nums text-slate-500">
                            {formatTimestampMs(r.timestamp_ms)}
                          </td>
                        </tr>
                      );
                    })}
                  </tbody>
                </table>
              </div>
            )}
          </section>
        )}

        {/* DeEco Macro-Economies */}
        <section className="border border-slate-200 bg-white">
          <div className="flex items-center justify-between border-b border-slate-200 px-5 py-3.5">
            <div className="flex items-center gap-2">
              <BarChart3 className="h-4 w-4 text-blue-600" />
              <div>
                <h3 className="text-sm font-semibold text-slate-900">
                  DeEco Macro-Economies ({economies.length})
                </h3>
                <p className="text-xs text-slate-500">
                  Deterministic CPI/PPI baskets, trade policy, monetary supply &amp; credit telemetry
                </p>
              </div>
            </div>
            <button
              type="button"
              onClick={() => void loadDeeco()}
              disabled={loadingDeeco}
              className="inline-flex items-center gap-1 border border-slate-200 bg-slate-50 px-2.5 py-1 text-xs font-medium text-slate-700 hover:bg-slate-100"
            >
              <RefreshCw className={`h-3 w-3 ${loadingDeeco ? "animate-spin" : ""}`} />
              <span>Refresh</span>
            </button>
          </div>

          {deecoStatus ? (
            <div className="px-5 py-5 text-xs text-slate-500">{deecoStatus}</div>
          ) : economies.length === 0 ? (
            <div className="px-5 py-5 text-xs text-slate-500">
              No DeEco macro-economies registered on this node yet.
            </div>
          ) : (
            <div className="space-y-4 p-5 text-xs">
              <div className="flex flex-wrap gap-2">
                {economies.map((eco) => (
                  <button
                    key={eco.economy_id}
                    type="button"
                    onClick={() => setSelectedEconomyId(eco.economy_id)}
                    className={`border px-3 py-1.5 font-mono text-xs ${
                      selectedEconomy?.economy_id === eco.economy_id
                        ? "border-blue-600 bg-blue-50 font-semibold text-blue-900"
                        : "border-slate-200 bg-white text-slate-700 hover:bg-slate-50"
                    }`}
                  >
                    {eco.name} ({eco.economy_id})
                  </button>
                ))}
              </div>

              {selectedEconomy && (
                <div className="space-y-4 border-t border-slate-100 pt-4">
                  <div className="grid grid-cols-2 gap-3 font-mono sm:grid-cols-4">
                    <div className="border border-slate-200 bg-slate-50 p-2.5">
                      <div className="text-[10px] text-slate-500">Base Token</div>
                      <HashChip value={selectedEconomy.base_token_id} head={8} tail={4} />
                    </div>
                    <div className="border border-slate-200 bg-slate-50 p-2.5">
                      <div className="text-[10px] text-slate-500">Tariff / Levy</div>
                      <div className="font-semibold text-slate-900">
                        {selectedEconomy.policy.import_tariff_bps} / {selectedEconomy.policy.export_levy_bps} bps
                      </div>
                    </div>
                    <div className="border border-slate-200 bg-slate-50 p-2.5">
                      <div className="text-[10px] text-slate-500">Min Reserve Ratio</div>
                      <div className="font-semibold text-slate-900">
                        {selectedEconomy.policy.minimum_reserve_ratio_bps} bps
                      </div>
                    </div>
                    <div className="border border-slate-200 bg-slate-50 p-2.5">
                      <div className="text-[10px] text-slate-500">Target Inflation</div>
                      <div className="font-semibold text-slate-900">
                        {selectedEconomy.policy.target_inflation_bps} bps
                      </div>
                    </div>
                  </div>

                  {macroReport && (
                    <div className="grid grid-cols-2 gap-3 font-mono sm:grid-cols-4">
                      <div className="border border-slate-200 p-2.5">
                        <div className="text-[10px] text-slate-500">CPI / PPI Index</div>
                        <div className="font-semibold text-slate-900">
                          {macroReport.cpi_index_bps ?? "—"} / {macroReport.ppi_index_bps ?? "—"} bps
                        </div>
                      </div>
                      <div className="border border-slate-200 p-2.5">
                        <div className="text-[10px] text-slate-500">Nominal / Real GDP</div>
                        <div className="font-semibold text-slate-900">
                          {macroReport.nominal_gdp} / {macroReport.real_gdp}
                        </div>
                      </div>
                      <div className="border border-slate-200 p-2.5">
                        <div className="text-[10px] text-slate-500">Trade Balance</div>
                        <div className="font-semibold text-slate-900">{macroReport.trade_balance}</div>
                      </div>
                      <div className="border border-slate-200 p-2.5">
                        <div className="text-[10px] text-slate-500">Reserve / Credit</div>
                        <div className="font-semibold text-slate-900">
                          {macroReport.reserve_ratio_bps ?? "—"} bps · {macroReport.defaulted_loans} def
                        </div>
                      </div>
                    </div>
                  )}
                </div>
              )}
            </div>
          )}
        </section>
      </div>

      <section className="h-fit border border-slate-200 bg-white">
        <div className="border-b border-slate-200 px-5 py-3.5">
          <h2 className="text-sm font-semibold text-slate-900">Signed Token Operations</h2>
          <p className="text-xs text-slate-500">Submitted via Rust SignedOperationHttpRequest</p>
        </div>

        <div className="grid grid-cols-3 border-b border-slate-200 bg-slate-50 text-[11px] font-medium">
          {(
            [
              { id: "transfer", label: "Transfer", icon: ArrowRightLeft },
              { id: "burn", label: "Drain", icon: Flame },
              { id: "create", label: "Issue", icon: Plus },
            ] as const
          ).map((tab) => {
            const Icon = tab.icon;
            const active = mode === tab.id;
            return (
              <button
                key={tab.id}
                type="button"
                onClick={() => setMode(tab.id)}
                className={`flex items-center justify-center gap-1 border-r border-slate-200 py-2.5 last:border-r-0 ${
                  active ? "bg-white font-semibold text-blue-600" : "text-slate-600 hover:bg-slate-100"
                }`}
              >
                <Icon className="h-3 w-3" />
                {tab.label}
              </button>
            );
          })}
        </div>

        <form onSubmit={handleSubmit} className="space-y-3.5 p-5 text-xs">
          <div>
            <label className="mb-1 block font-medium text-slate-700">Active Signer</label>
            <div className="rounded border border-slate-200 bg-slate-50 p-2.5 font-mono text-xs">
              {activeSigner ? (
                <div className="flex items-center justify-between">
                  <div>
                    <div className="font-semibold text-slate-900">{activeSigner.label}</div>
                    <div className="text-[11px] text-slate-500">
                      auth_ratio = {authRatio !== null ? `${authRatio} / 1000` : "Unavailable"}
                    </div>
                  </div>
                  <span
                    className={
                      authRatio === null
                        ? "text-slate-500"
                        : authRatio >= 700
                          ? "font-bold text-emerald-700"
                          : "text-amber-700"
                    }
                  >
                    {authRatio === null
                      ? "Unavailable"
                      : authRatio >= 700
                        ? "50% Fee Discount"
                        : "Base Fee Rate"}
                  </span>
                </div>
              ) : (
                <div className="flex items-center justify-between text-amber-700">
                  <span>No signer unlocked</span>
                  <button type="button" onClick={onOpenWallets} className="underline">
                    Select in Wallets
                  </button>
                </div>
              )}
            </div>
          </div>

          {mode !== "create" && (
            <>
              <div>
                <label className="mb-1 block font-medium text-slate-700">Token</label>
                <select
                  value={activeToken?.token_id ?? ""}
                  onChange={(e) => setSelectedTokenId(e.target.value)}
                  className="w-full border border-slate-300 bg-white px-2.5 py-2 font-mono text-xs focus:border-blue-600 focus:outline-none"
                >
                  {tokens.map((t) => (
                    <option key={t.token_id} value={t.token_id}>
                      {t.symbol} — {t.name}
                    </option>
                  ))}
                </select>
              </div>
              <div>
                <label className="mb-1 block font-medium text-slate-700">Source Wallet</label>
                <select
                  value={fromWallet}
                  onChange={(e) => setFromWallet(e.target.value)}
                  className="w-full border border-slate-300 bg-white px-2.5 py-2 font-mono text-xs focus:border-blue-600 focus:outline-none"
                >
                  {wallets.map((w) => (
                    <option key={w.wallet_id} value={w.wallet_id}>
                      {w.label} ({shortenHash(w.wallet_id, 8, 6)})
                    </option>
                  ))}
                </select>
              </div>
            </>
          )}

          {mode === "transfer" && (
            <div>
              <label className="mb-1 block font-medium text-slate-700">Recipient Wallet</label>
              <select
                value={toWallet}
                onChange={(e) => setToWallet(e.target.value)}
                className="w-full border border-slate-300 bg-white px-2.5 py-2 font-mono text-xs focus:border-blue-600 focus:outline-none"
              >
                {wallets.map((w) => (
                  <option key={w.wallet_id} value={w.wallet_id}>
                    {w.label} ({shortenHash(w.wallet_id, 8, 6)})
                  </option>
                ))}
              </select>
            </div>
          )}

          {mode !== "create" && (
            <>
              <div>
                <div className="mb-1 flex items-center justify-between">
                  <label className="font-medium text-slate-700">
                    Amount ({useAtomicUnits ? "Atomic u128" : activeToken?.symbol ?? "Tokens"})
                  </label>
                  <label className="flex cursor-pointer items-center gap-1.5 text-[11px] text-slate-500">
                    <input
                      type="checkbox"
                      checked={useAtomicUnits}
                      onChange={(e) => setUseAtomicUnits(e.target.checked)}
                      className="h-3 w-3 accent-blue-600"
                    />
                    Atomic units
                  </label>
                </div>
                <input
                  type="text"
                  required
                  value={amountInput}
                  onChange={(e) => setAmountInput(e.target.value)}
                  placeholder={useAtomicUnits ? "10000" : "100"}
                  className="w-full border border-slate-300 px-2.5 py-2 font-mono text-xs focus:border-blue-600 focus:outline-none"
                />
              </div>

              {mode === "transfer" && drainPreview && (
                <div className="space-y-1 rounded border border-blue-200 bg-blue-50/60 p-3 font-mono text-[11px] text-blue-900">
                  <div className="font-semibold">
                    Scope-Derived Drain Preview ({transferScope ?? "UNKNOWN"}):
                  </div>
                  <div>Rate: {drainPreview.effectiveBps} bps ({drainPreview.discounted ? "50% discounted" : "base"})</div>
                  <div>Fee Collected: {drainPreview.totalFee.toString()} units</div>
                  <div>Net to Recipient: {drainPreview.netReceived.toString()} units</div>
                </div>
              )}
              {mode === "transfer" && !drainPreview && (
                <div className="space-y-1 rounded border border-amber-200 bg-amber-50/70 p-3 font-mono text-[11px] text-amber-900">
                  <div className="font-semibold">
                    {baseDrainBps !== null && authRatio === null
                      ? `Transfer Drain Policy: AUTH RATIO UNAVAILABLE (${transferScope ?? "UNAVAILABLE"})`
                      : `Transfer Drain Policy: UNCONFIGURED (${transferScope ?? "SELECT_WALLETS"})`}
                  </div>
                  <div>
                    {baseDrainBps !== null && authRatio === null
                      ? "Wallet auth_ratio unavailable — cannot preview fee discount tier."
                      : "Protocol fails closed for transfers whose scope drain rate is unconfigured."}
                  </div>
                </div>
              )}
            </>
          )}

          {mode === "create" && (
            <>
              <div className="grid grid-cols-2 gap-3">
                <div>
                  <label className="mb-1 block font-medium text-slate-700">Name</label>
                  <input
                    type="text"
                    required
                    value={newTokenName}
                    onChange={(e) => setNewTokenName(e.target.value)}
                    placeholder="VECTOR FUEL"
                    className="w-full border border-slate-300 px-2.5 py-2 text-xs focus:border-blue-600 focus:outline-none"
                  />
                </div>
                <div>
                  <label className="mb-1 block font-medium text-slate-700">Symbol</label>
                  <input
                    type="text"
                    required
                    value={newTokenSymbol}
                    onChange={(e) => setNewTokenSymbol(e.target.value)}
                    placeholder="VFL"
                    className="w-full border border-slate-300 px-2.5 py-2 font-mono text-xs uppercase focus:border-blue-600 focus:outline-none"
                  />
                </div>
              </div>
              {!ghostToken && (
                <div>
                  <label className="mb-1 block font-medium text-slate-700">Issuer Wallet</label>
                  <select
                    value={newTokenWallet}
                    onChange={(e) => setNewTokenWallet(e.target.value)}
                    required={!ghostToken}
                    className="w-full border border-slate-300 bg-white px-2.5 py-2 font-mono text-xs focus:border-blue-600 focus:outline-none"
                  >
                    {wallets.map((w) => (
                      <option key={w.wallet_id} value={w.wallet_id}>
                        {w.label} ({w.wallet_id})
                      </option>
                    ))}
                  </select>
                </div>
              )}
              <div className="grid grid-cols-2 gap-3">
                <div>
                  <label className="mb-1 block font-medium text-slate-700">Initial Supply</label>
                  <input
                    type="number"
                    min={1}
                    required
                    value={newTokenInitialSupply}
                    onChange={(e) => setNewTokenInitialSupply(e.target.value)}
                    className="w-full border border-slate-300 px-2.5 py-2 font-mono text-xs focus:border-blue-600 focus:outline-none"
                  />
                </div>
                <div>
                  <label className="mb-1 block font-medium text-slate-700">Max Supply</label>
                  <input
                    type="number"
                    min={1}
                    required
                    value={newTokenMaxSupply}
                    onChange={(e) => setNewTokenMaxSupply(e.target.value)}
                    className="w-full border border-slate-300 px-2.5 py-2 font-mono text-xs focus:border-blue-600 focus:outline-none"
                  />
                </div>
              </div>
              <div className="grid grid-cols-2 gap-3">
                <div>
                  <label className="mb-1 block font-medium text-slate-700">Drain Rate (bps)</label>
                  <input
                    type="number"
                    required
                    min={0}
                    max={10000}
                    value={newTokenDrainBps}
                    onChange={(e) => setNewTokenDrainBps(e.target.value)}
                    className="w-full border border-slate-300 px-2.5 py-2 font-mono text-xs focus:border-blue-600 focus:outline-none"
                  />
                </div>
                <div>
                  <label className="mb-1 block font-medium text-slate-700">Purpose</label>
                  <input
                    type="text"
                    required
                    value={newTokenPolicy}
                    onChange={(e) => setNewTokenPolicy(e.target.value)}
                    className="w-full border border-slate-300 px-2.5 py-2 text-xs focus:border-blue-600 focus:outline-none"
                  />
                </div>
              </div>
              <label className="flex cursor-pointer items-center gap-2 text-xs text-slate-700">
                <input
                  type="checkbox"
                  checked={ghostToken}
                  onChange={(e) => setGhostToken(e.target.checked)}
                  className="h-3.5 w-3.5 accent-purple-600"
                />
                Ghost Token (escrowed under ghost_custody:: without wallet owner)
              </label>
            </>
          )}

          <button
            type="submit"
            disabled={submitting || !activeSigner}
            className="w-full bg-blue-600 px-4 py-2.5 text-xs font-medium text-white transition-colors hover:bg-blue-700 disabled:opacity-50"
          >
            {submitting
              ? "Submitting Signed Operation..."
              : mode === "transfer"
                ? "Sign & TransferToken"
                : mode === "burn"
                  ? "Sign & DrainToken"
                  : "Sign & CreateToken"}
          </button>
        </form>
      </section>
    </div>
  );
}
