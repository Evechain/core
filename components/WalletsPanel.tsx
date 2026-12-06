"use client";

import { useEffect, useState, type FormEvent } from "react";
import { History, KeyRound, Plus, ShieldCheck } from "lucide-react";
import { extractOperationLabel, formatTimestampMs, shortenHash } from "@/lib/format";
import {
  derivePublicKeyFromPrivateHex,
  deriveWalletIdClient,
  generateBrowserKeypair,
  signTransactionEnvelopeClient,
} from "@/lib/client-crypto";
import { HashChip, VerificationTag } from "./StatusBadge";
import type {
  BrowserSignerKey,
  CanonicalEventDto,
  RegionDto,
  WalletDto,
} from "@/lib/types";

interface WalletsPanelProps {
  networkId: string;
  wallets: WalletDto[];
  regions: RegionDto[];
  focusId?: string | null;
  signerKeys: Record<string, BrowserSignerKey>;
  activeSignerId: string | null;
  onSelectSigner: (walletId: string) => void;
  onAddSigner: (key: BrowserSignerKey) => void;
  onRefresh: () => Promise<void>;
  onNotify: (kind: "success" | "error", msg: string) => void;
}

export function WalletsPanel({
  networkId,
  wallets,
  regions,
  focusId,
  signerKeys,
  activeSignerId,
  onSelectSigner,
  onAddSigner,
  onRefresh,
  onNotify,
}: WalletsPanelProps) {
  const [label, setLabel] = useState("");
  const [regionId, setRegionId] = useState(regions[0]?.region_id ?? "");
  const [ghostWallet, setGhostWallet] = useState(false);
  const [submitting, setSubmitting] = useState(false);

  const [importLabel, setImportLabel] = useState("");
  const [importPrivateHex, setImportPrivateHex] = useState("");
  const [importing, setImporting] = useState(false);

  const [issuedCustody, setIssuedCustody] = useState<BrowserSignerKey | null>(null);
  const [copiedKey, setCopiedKey] = useState<string | null>(null);

  const [selectedWalletId, setSelectedWalletId] = useState<string | null>(
    wallets[0]?.wallet_id ?? null,
  );
  const [walletHistory, setWalletHistory] = useState<CanonicalEventDto[]>([]);
  const [loadingHistory, setLoadingHistory] = useState(false);
  const [historyError, setHistoryError] = useState<string | null>(null);

  useEffect(() => {
    if (focusId && wallets.some((w) => w.wallet_id === focusId)) {
      setSelectedWalletId(focusId);
    }
  }, [focusId, wallets]);

  const selectedWallet =
    wallets.find((w) => w.wallet_id === selectedWalletId) ?? wallets[0] ?? null;

  useEffect(() => {
    if (!selectedWallet) {
      setWalletHistory([]);
      return;
    }
    let cancelled = false;
    async function loadHistory(walletId: string) {
      setLoadingHistory(true);
      setHistoryError(null);
      try {
        const res = await fetch(`/api/wallets/${encodeURIComponent(walletId)}/transactions`, {
          cache: "no-store",
        });
        const data = (await res.json()) as { events?: CanonicalEventDto[]; error?: string };
        if (!cancelled) {
          if (!res.ok) {
            setHistoryError(data.error ?? "Wallet transaction history unavailable");
            setWalletHistory([]);
          } else {
            setWalletHistory(data.events ?? []);
          }
        }
      } catch (err) {
        if (!cancelled) {
          setHistoryError(err instanceof Error ? err.message : "Failed to load transactions");
          setWalletHistory([]);
        }
      } finally {
        if (!cancelled) setLoadingHistory(false);
      }
    }
    void loadHistory(selectedWallet.wallet_id);
    return () => {
      cancelled = true;
    };
  }, [selectedWallet?.wallet_id]);

  const activeSigner = activeSignerId ? signerKeys[activeSignerId] : null;

  async function copyText(key: string, val: string) {
    try {
      await navigator.clipboard?.writeText(val);
    } catch {
      // ignore
    }
    setCopiedKey(key);
    setTimeout(() => setCopiedKey((prev) => (prev === key ? null : prev)), 1500);
  }

  async function handleGenerateKeypair() {
    const kp = await generateBrowserKeypair();
    const signerKey: BrowserSignerKey = {
      wallet_id: kp.wallet_id,
      public_key_hex: kp.public_key_hex,
      private_key_hex: kp.private_key_hex,
      label: label.trim() || "Ephemeral Ed25519 Keypair",
    };
    onAddSigner(signerKey);
    setIssuedCustody(signerKey);
    onNotify("success", `Generated in-memory Ed25519 signer (${shortenHash(kp.public_key_hex, 12, 8)})`);
  }

  async function handleCreateOnChainWallet(e: FormEvent) {
    e.preventDefault();
    const signerToUse = activeSigner;
    if (!signerToUse) {
      await handleGenerateKeypair();
      onNotify("error", "Unlocked a fresh signer keypair. Register participant scope if required, then click Submit CreateWallet.");
      return;
    }

    setSubmitting(true);
    try {
      const cleanName = label.trim() || "User Wallet";
      const envelope = await signTransactionEnvelopeClient({
        privateKeyHex: signerToUse.private_key_hex,
        actorPubkey: signerToUse.public_key_hex,
        networkId,
        requestId: `wlt_${Date.now()}`,
        nonce: Date.now(),
        timestampMs: Date.now(),
        operation: {
          op: "CreateWallet",
          payload: {
            region_id: ghostWallet ? "" : regionId.trim(),
            name: cleanName,
            ghost: ghostWallet,
          },
        },
      });

      const res = await fetch("/api/wallets", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(envelope),
      });
      const data = (await res.json()) as { entity_id?: string; error?: string };
      if (!res.ok) {
        onNotify("error", data.error ?? "CreateWallet transaction rejected");
        return;
      }

      if (data.entity_id) {
        onAddSigner({
          ...signerToUse,
          wallet_id: data.entity_id,
          label: cleanName,
        });
        setSelectedWalletId(data.entity_id);
      }
      setLabel("");
      await onRefresh();
      onNotify("success", `Created on-chain wallet ${cleanName} (${data.entity_id ?? "ok"})`);
    } catch (err) {
      onNotify("error", err instanceof Error ? err.message : "Failed to create wallet");
    } finally {
      setSubmitting(false);
    }
  }

  async function handleImportWallet(e: FormEvent) {
    e.preventDefault();
    setImporting(true);
    try {
      const cleanHex = importPrivateHex.trim().toLowerCase();
      const pubkey = await derivePublicKeyFromPrivateHex(cleanHex);
      const matchingWallet = wallets.find((w) => w.public_key_hex.toLowerCase() === pubkey);
      const cleanLabel = importLabel.trim() || matchingWallet?.label || "Imported Keypair";

      const signerKey: BrowserSignerKey = {
        wallet_id: matchingWallet?.wallet_id ?? deriveWalletIdClient(pubkey),
        public_key_hex: pubkey,
        private_key_hex: cleanHex,
        label: cleanLabel,
      };

      onAddSigner(signerKey);
      setImportPrivateHex("");
      setImportLabel("");
      onNotify("success", `Loaded in-memory signer ${cleanLabel} (${shortenHash(pubkey, 10, 6)})`);
    } catch (err) {
      onNotify("error", err instanceof Error ? err.message : "Invalid private signing key");
    } finally {
      setImporting(false);
    }
  }

  return (
    <div className="grid grid-cols-1 gap-6 xl:grid-cols-3">
      <div className="space-y-6 xl:col-span-2">
        {issuedCustody && (
          <section className="border border-emerald-300 bg-emerald-50/70 p-5 text-xs">
            <div className="flex items-center justify-between border-b border-emerald-200 pb-3">
              <div className="flex items-center gap-2 font-semibold text-emerald-900">
                <ShieldCheck className="h-4 w-4 text-emerald-600" />
                <span>Ephemeral Browser Keypair Generated (Held in Memory Only)</span>
              </div>
              <button
                type="button"
                onClick={() => setIssuedCustody(null)}
                className="text-emerald-700 hover:text-emerald-900"
              >
                Dismiss
              </button>
            </div>
            <p className="mt-2 text-emerald-800">
              Private keys stay in browser memory only and are never written to localStorage or sent to the server.
            </p>
            <div className="mt-3 space-y-2 font-mono">
              <div className="flex items-center justify-between border border-emerald-200 bg-white p-2">
                <span>Derived ID: {issuedCustody.wallet_id}</span>
                <button
                  type="button"
                  onClick={() => copyText("wid", issuedCustody.wallet_id)}
                  className="text-blue-600 hover:underline"
                >
                  {copiedKey === "wid" ? "Copied!" : "Copy"}
                </button>
              </div>
              <div className="flex items-center justify-between border border-emerald-200 bg-white p-2">
                <span>Public Key: {shortenHash(issuedCustody.public_key_hex, 16, 12)}</span>
                <button
                  type="button"
                  onClick={() => copyText("pub", issuedCustody.public_key_hex)}
                  className="text-blue-600 hover:underline"
                >
                  {copiedKey === "pub" ? "Copied!" : "Copy Pubkey"}
                </button>
              </div>
              <div className="flex items-center justify-between border border-emerald-200 bg-white p-2">
                <span className="break-all">Private Key Hex: {issuedCustody.private_key_hex}</span>
                <button
                  type="button"
                  onClick={() => copyText("priv", issuedCustody.private_key_hex)}
                  className="ml-2 shrink-0 text-blue-600 hover:underline"
                >
                  {copiedKey === "priv" ? "Copied!" : "Copy Secret"}
                </button>
              </div>
            </div>
          </section>
        )}

        <section className="border border-slate-200 bg-white">
          <div className="border-b border-slate-200 px-5 py-3.5">
            <h2 className="text-sm font-semibold text-slate-900">Ledger Wallets &amp; Matching Signers</h2>
            <p className="text-xs text-slate-500">
              Click any wallet row to inspect authorized keys, receive policy, 3D vector balances, and transaction history
            </p>
          </div>

          <div className="overflow-x-auto">
            <table className="w-full border-collapse text-left text-xs">
              <thead>
                <tr className="border-b border-slate-200 bg-slate-50 text-[11px] font-medium uppercase tracking-wider text-slate-500">
                  <th className="px-5 py-2.5">Wallet / Label</th>
                  <th className="px-4 py-2.5">Wallet ID</th>
                  <th className="px-4 py-2.5">Auth Ratio</th>
                  <th className="px-4 py-2.5 text-right">Balances / Keys</th>
                  <th className="px-5 py-2.5 text-right">Signer Status</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-slate-100">
                {wallets.map((w) => {
                  const matchingKey = Object.values(signerKeys).find(
                    (k) =>
                      k.wallet_id === w.wallet_id ||
                      k.public_key_hex.toLowerCase() === w.public_key_hex.toLowerCase(),
                  );
                  const isActiveSigner = Boolean(matchingKey && activeSignerId === matchingKey.wallet_id);
                  const isRowSelected = selectedWallet?.wallet_id === w.wallet_id;
                  return (
                    <tr
                      key={w.wallet_id}
                      onClick={() => setSelectedWalletId(w.wallet_id)}
                      className={`cursor-pointer ${isRowSelected ? "bg-blue-50/50" : "hover:bg-slate-50"}`}
                    >
                      <td className="px-5 py-3">
                        <div className="font-semibold text-slate-900">
                          {w.label} {w.ghost ? "· GHOST" : ""}
                        </div>
                        <div className="font-mono text-[11px] text-slate-400">
                          {w.region_id ? shortenHash(w.region_id, 10, 6) : "NETWORK (Ghost)"}
                          {` · rx=${w.receive_policy?.mode ?? "OPEN"}`}
                        </div>
                      </td>
                      <td className="px-4 py-3 font-mono text-slate-700">{w.wallet_id}</td>
                      <td className="px-4 py-3 font-mono tabular-nums text-slate-800">
                        {w.auth_ratio !== null ? (
                          <>
                            <span
                              className={
                                w.auth_ratio >= 700
                                  ? "font-semibold text-emerald-700"
                                  : "text-amber-700"
                              }
                            >
                              {w.auth_ratio} / 1000
                            </span>
                            <div className="text-[10px] text-slate-400">
                              {w.auth_ratio >= 700 ? "Discount tier (>=700)" : "Standard tier (<700)"}
                            </div>
                          </>
                        ) : (
                          <>
                            <span className="text-slate-500">Unavailable</span>
                            <div className="text-[10px] text-slate-400">No balance ratio recorded</div>
                          </>
                        )}
                      </td>
                      <td className="px-4 py-3 text-right font-mono tabular-nums text-slate-700">
                        {w.balances.length} tok · {w.authorized_keys?.length ?? 0} keys
                      </td>
                      <td className="px-5 py-3 text-right">
                        {matchingKey ? (
                          <button
                            type="button"
                            onClick={(ev) => {
                              ev.stopPropagation();
                              onSelectSigner(matchingKey.wallet_id);
                            }}
                            className={`border px-2.5 py-1 text-xs font-medium ${
                              isActiveSigner
                                ? "border-emerald-600 bg-emerald-600 text-white"
                                : "border-emerald-200 bg-emerald-50 text-emerald-800 hover:bg-emerald-100"
                            }`}
                          >
                            {isActiveSigner ? "Active Signer" : "Select Signer"}
                          </button>
                        ) : (
                          <span className="font-mono text-[11px] text-slate-400">Locked (Import Key)</span>
                        )}
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        </section>

        {/* Selected Wallet Detail Inspector */}
        {selectedWallet && (
          <section className="border border-slate-200 bg-white">
            <div className="flex flex-wrap items-center justify-between gap-2 border-b border-slate-200 px-5 py-3.5">
              <div>
                <h3 className="text-sm font-semibold text-slate-900">
                  Wallet Inspector · {selectedWallet.label}
                </h3>
                <p className="font-mono text-[11px] text-slate-500">{selectedWallet.wallet_id}</p>
              </div>
              <div className="flex items-center gap-2 text-xs">
                <span className="font-mono text-slate-500">
                  Threshold {selectedWallet.approval_threshold ?? 1}
                </span>
                <VerificationTag status={selectedWallet.receive_policy?.mode ?? "OPEN"} />
              </div>
            </div>

            <div className="divide-y divide-slate-100 px-5 text-xs">
              <div className="flex flex-col justify-between gap-1 py-2.5 sm:flex-row">
                <span className="text-slate-500">Owner Public Key</span>
                <HashChip value={selectedWallet.public_key_hex} head={14} tail={10} />
              </div>
              <div className="flex flex-col justify-between gap-1 py-2.5 sm:flex-row">
                <span className="text-slate-500">Scope Binding</span>
                <span className="font-mono text-slate-800">
                  space={selectedWallet.space_id || "NETWORK"} · region={selectedWallet.region_id || "GHOST"}
                </span>
              </div>
              <div className="py-3">
                <div className="mb-2 font-medium text-slate-700">
                  Authorized Key Bindings ({selectedWallet.authorized_keys?.length ?? 0})
                </div>
                {(selectedWallet.authorized_keys?.length ?? 0) === 0 ? (
                  <div className="font-mono text-[11px] text-slate-400">
                    No delegated sub-keys attached; primary owner pubkey authorizes operations.
                  </div>
                ) : (
                  <div className="overflow-x-auto border border-slate-200">
                    <table className="w-full border-collapse text-left text-[11px]">
                      <thead>
                        <tr className="border-b border-slate-200 bg-slate-50 uppercase text-slate-500">
                          <th className="px-3 py-1.5">Public Key</th>
                          <th className="px-3 py-1.5">Role / Permissions</th>
                          <th className="px-3 py-1.5">Token Limit</th>
                          <th className="px-3 py-1.5 text-right">Status</th>
                        </tr>
                      </thead>
                      <tbody className="divide-y divide-slate-100 font-mono">
                        {selectedWallet.authorized_keys?.map((kb) => (
                          <tr key={`${kb.public_key_hex}-${kb.added_at_ms}`}>
                            <td className="px-3 py-1.5 text-slate-800">
                              {shortenHash(kb.public_key_hex, 10, 6)}
                            </td>
                            <td className="px-3 py-1.5 text-slate-600">
                              {kb.role} [{kb.permissions.join(", ") || "ALL"}]
                            </td>
                            <td className="px-3 py-1.5 text-slate-600">
                              {kb.max_amount_per_op ?? "unlimited"}
                            </td>
                            <td className="px-3 py-1.5 text-right">
                              <VerificationTag status={kb.revoked ? "REVOKED" : "ACTIVE"} />
                            </td>
                          </tr>
                        ))}
                      </tbody>
                    </table>
                  </div>
                )}
              </div>

              <div className="py-3">
                <div className="mb-2 font-medium text-slate-700">
                  3D Vector Token Balances [token, auth_ratio_au, energy] ({selectedWallet.balances.length})
                </div>
                {selectedWallet.balances.length === 0 ? (
                  <div className="font-mono text-[11px] text-slate-400">Zero token balances held.</div>
                ) : (
                  <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
                    {selectedWallet.balances.map((b) => (
                      <div key={`${b.token_id}-${b.version}`} className="border border-slate-200 bg-slate-50 p-2.5 font-mono text-[11px]">
                        <div className="font-semibold text-slate-900">{b.token_id}</div>
                        <div className="mt-0.5 text-slate-700">
                          [{b.vector?.token ?? b.balance}, {b.vector?.auth_ratio_au ?? "—"}, {b.vector?.energy ?? "0"}]
                        </div>
                      </div>
                    ))}
                  </div>
                )}
              </div>

              <div className="py-3">
                <div className="mb-2 flex items-center justify-between">
                  <span className="inline-flex items-center gap-1.5 font-medium text-slate-700">
                    <History className="h-3.5 w-3.5 text-blue-600" />
                    Wallet Ledger Events ({walletHistory.length})
                  </span>
                  {loadingHistory && <span className="font-mono text-[11px] text-slate-400">Loading...</span>}
                </div>
                {historyError ? (
                  <div className="font-mono text-[11px] text-slate-500">{historyError}</div>
                ) : walletHistory.length === 0 ? (
                  <div className="font-mono text-[11px] text-slate-400">No ledger events indexed for this wallet.</div>
                ) : (
                  <div className="max-h-44 divide-y divide-slate-100 overflow-auto border border-slate-200">
                    {walletHistory.map((ev) => (
                      <div key={ev.event_hash} className="flex items-center justify-between px-3 py-1.5 font-mono text-[11px]">
                        <span className="font-medium text-slate-900">
                          #{ev.logical_clock} · {extractOperationLabel(ev.operation)}
                        </span>
                        <span className="text-slate-500">
                          {shortenHash(ev.event_hash, 8, 6)} · {formatTimestampMs(ev.timestamp)}
                        </span>
                      </div>
                    ))}
                  </div>
                )}
              </div>
            </div>
          </section>
        )}
      </div>

      <div className="space-y-6">
        <section className="border border-slate-200 bg-white">
          <div className="flex items-center justify-between border-b border-slate-200 px-5 py-3.5">
            <div>
              <h2 className="text-sm font-semibold text-slate-900">Create On-Chain Wallet</h2>
              <p className="text-xs text-slate-500">Submit signed CreateWallet envelope</p>
            </div>
            <button
              type="button"
              onClick={() => void handleGenerateKeypair()}
              className="inline-flex items-center gap-1 border border-slate-200 bg-slate-50 px-2.5 py-1 text-[11px] font-medium text-slate-700 hover:bg-slate-100"
            >
              <KeyRound className="h-3 w-3" />
              New Keypair
            </button>
          </div>
          <form onSubmit={handleCreateOnChainWallet} className="space-y-3.5 p-5 text-xs">
            <div>
              <label className="mb-1 block font-medium text-slate-700">Wallet Name</label>
              <input
                type="text"
                required
                value={label}
                onChange={(e) => setLabel(e.target.value)}
                placeholder="treasury-wallet"
                className="w-full border border-slate-300 px-2.5 py-2 text-xs focus:border-blue-600 focus:outline-none"
              />
            </div>
            {!ghostWallet && (
              <div>
                <label className="mb-1 block font-medium text-slate-700">Region Association</label>
                <select
                  value={regionId}
                  onChange={(e) => setRegionId(e.target.value)}
                  required={!ghostWallet}
                  className="w-full border border-slate-300 bg-white px-2.5 py-2 font-mono text-xs focus:border-blue-600 focus:outline-none"
                >
                  <option value="">Select Region...</option>
                  {regions.map((r) => (
                    <option key={r.region_id} value={r.region_id}>
                      {r.region_name} ({r.region_prefix ?? r.region_id})
                    </option>
                  ))}
                </select>
              </div>
            )}
            <label className="flex cursor-pointer items-center gap-2 text-xs text-slate-700">
              <input
                type="checkbox"
                checked={ghostWallet}
                onChange={(e) => setGhostWallet(e.target.checked)}
                className="h-3.5 w-3.5 accent-purple-600"
              />
              Ghost Wallet (parentless under Network scope)
            </label>
            <button
              type="submit"
              disabled={submitting}
              className="inline-flex w-full items-center justify-center gap-1.5 bg-blue-600 px-4 py-2.5 text-xs font-medium text-white transition-colors hover:bg-blue-700 disabled:opacity-50"
            >
              <Plus className="h-3.5 w-3.5" />
              {submitting ? "Submitting CreateWallet..." : activeSigner ? "Sign & Create On-Chain Wallet" : "Generate Ephemeral Signer"}
            </button>
          </form>
        </section>

        <section className="border border-slate-200 bg-white">
          <div className="border-b border-slate-200 px-5 py-3.5">
            <h2 className="text-sm font-semibold text-slate-900">Import Ed25519 Private Key</h2>
            <p className="text-xs text-slate-500">Held in browser memory for current session only</p>
          </div>
          <form onSubmit={handleImportWallet} className="space-y-3.5 p-5 text-xs">
            <div>
              <label className="mb-1 block font-medium text-slate-700">Signer Label</label>
              <input
                type="text"
                required
                value={importLabel}
                onChange={(e) => setImportLabel(e.target.value)}
                placeholder="My Keypair"
                className="w-full border border-slate-300 px-2.5 py-2 text-xs focus:border-blue-600 focus:outline-none"
              />
            </div>
            <div>
              <label className="mb-1 block font-medium text-slate-700">Private Key Hex (32 bytes / 64 hex)</label>
              <input
                type="password"
                required
                value={importPrivateHex}
                onChange={(e) => setImportPrivateHex(e.target.value)}
                placeholder="64-character hex seed..."
                className="w-full border border-slate-300 px-2.5 py-2 font-mono text-xs focus:border-blue-600 focus:outline-none"
              />
            </div>
            <button
              type="submit"
              disabled={importing}
              className="w-full bg-slate-900 px-4 py-2 text-xs font-medium text-white hover:bg-slate-800 disabled:opacity-50"
            >
              {importing ? "Importing..." : "Load In-Memory Signer"}
            </button>
          </form>
        </section>
      </div>
    </div>
  );
}
