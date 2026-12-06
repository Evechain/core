"use client";

import { useEffect, useState } from "react";
import { ArrowRight, Search, X } from "lucide-react";
import type { ExplorerTabId } from "./EveIntelligencePanel";

interface SearchHit {
  category: string;
  id: string;
  title: string;
  subtitle: string;
  tab: ExplorerTabId;
  exact: boolean;
}

interface GlobalSearchModalProps {
  open: boolean;
  onClose: () => void;
  onSelectHit: (tab: ExplorerTabId, id: string, category: string) => void;
}

const SUGGESTIONS = ["spc_", "reg_", "wlt_", "tok_", "nod_", "cnt_", "ln_", "tx_", "ent_"];

export function GlobalSearchModal({ open, onClose, onSelectHit }: GlobalSearchModalProps) {
  const [query, setQuery] = useState("");
  const [loading, setLoading] = useState(false);
  const [results, setResults] = useState<SearchHit[]>([]);
  const [hint, setHint] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [recent, setRecent] = useState<string[]>([]);

  useEffect(() => {
    if (!open) return;
    const trimmed = query.trim();
    if (!trimmed) {
      setResults([]);
      setHint(null);
      setError(null);
      return;
    }

    const controller = new AbortController();
    const timer = setTimeout(async () => {
      setLoading(true);
      setError(null);
      try {
        const res = await fetch(`/api/search?q=${encodeURIComponent(trimmed)}`, {
          signal: controller.signal,
        });
        const data = (await res.json()) as {
          results?: SearchHit[];
          hint?: string | null;
          error?: string;
        };
        if (!res.ok) {
          setError(data.error ?? "Search unavailable");
          setResults([]);
        } else {
          setResults(data.results ?? []);
          setHint(data.hint ?? null);
        }
      } catch (err) {
        if ((err as Error).name !== "AbortError") {
          setError(err instanceof Error ? err.message : "Search failed");
        }
      } finally {
        setLoading(false);
      }
    }, 180);

    return () => {
      controller.abort();
      clearTimeout(timer);
    };
  }, [open, query]);

  if (!open) return null;

  function chooseHit(hit: SearchHit) {
    setRecent((prev) => [hit.id, ...prev.filter((r) => r !== hit.id)].slice(0, 5));
    onSelectHit(hit.tab, hit.id, hit.category);
    onClose();
  }

  return (
    <div className="fixed inset-0 z-50 flex items-start justify-center bg-slate-900/50 p-4 pt-16 sm:pt-24">
      <div className="w-full max-w-2xl border border-slate-300 bg-white shadow-xl">
        <div className="flex items-center gap-2 border-b border-slate-200 px-4 py-3">
          <Search className="h-4 w-4 text-slate-400" />
          <input
            type="text"
            autoFocus
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="Search IDs, hashes, pubkeys, spaces, regions, tokens, wallets, contracts, loans, tx_..."
            className="w-full text-sm text-slate-900 placeholder:text-slate-400 focus:outline-none"
          />
          <button
            type="button"
            onClick={onClose}
            aria-label="Close search"
            className="border border-slate-200 p-1 text-slate-500 hover:bg-slate-50 hover:text-slate-900"
          >
            <X className="h-3.5 w-3.5" />
          </button>
        </div>

        <div className="max-h-96 overflow-y-auto p-4 text-xs">
          {!query.trim() && (
            <div className="space-y-4">
              <div>
                <div className="mb-1.5 text-[10px] font-semibold uppercase tracking-wider text-slate-400">
                  Prefix Suggestions
                </div>
                <div className="flex flex-wrap gap-1.5">
                  {SUGGESTIONS.map((prefix) => (
                    <button
                      key={prefix}
                      type="button"
                      onClick={() => setQuery(prefix)}
                      className="border border-slate-200 bg-slate-50 px-2 py-1 font-mono text-[11px] text-slate-700 hover:bg-slate-100"
                    >
                      {prefix}
                    </button>
                  ))}
                </div>
              </div>
              {recent.length > 0 && (
                <div>
                  <div className="mb-1.5 text-[10px] font-semibold uppercase tracking-wider text-slate-400">
                    Recent Lookups
                  </div>
                  <div className="flex flex-wrap gap-1.5">
                    {recent.map((r) => (
                      <button
                        key={r}
                        type="button"
                        onClick={() => setQuery(r)}
                        className="border border-slate-200 bg-white px-2 py-1 font-mono text-[11px] text-slate-700 hover:bg-slate-50"
                      >
                        {r}
                      </button>
                    ))}
                  </div>
                </div>
              )}
            </div>
          )}

          {loading && <div className="py-4 font-mono text-slate-500">Searching live node state…</div>}
          {error && <div className="border border-red-200 bg-red-50 p-3 text-red-800">{error}</div>}
          {!loading && !error && query.trim() && results.length === 0 && (
            <div className="border border-slate-200 bg-slate-50 p-4 text-slate-700">
              {hint ?? `No matching entities found for "${query.trim()}".`}
            </div>
          )}

          {results.length > 0 && (
            <div className="divide-y divide-slate-100 border border-slate-200">
              {results.map((hit, idx) => (
                <button
                  key={`${hit.category}-${hit.id}-${idx}`}
                  type="button"
                  onClick={() => chooseHit(hit)}
                  className="flex w-full items-center justify-between gap-3 px-3.5 py-2.5 text-left hover:bg-slate-50"
                >
                  <div className="min-w-0">
                    <div className="flex items-center gap-2">
                      <span className="border border-slate-200 bg-slate-100 px-1.5 py-0.5 font-mono text-[10px] uppercase text-slate-700">
                        {hit.category}
                      </span>
                      <span className="truncate font-semibold text-slate-900">{hit.title}</span>
                    </div>
                    <div className="mt-0.5 truncate font-mono text-[11px] text-slate-500">
                      {hit.subtitle}
                    </div>
                  </div>
                  <ArrowRight className="h-3.5 w-3.5 shrink-0 text-slate-400" />
                </button>
              ))}
            </div>
          )}
        </div>

        <div className="flex items-center justify-between border-t border-slate-200 bg-slate-50 px-4 py-2 font-mono text-[11px] text-slate-500">
          <span>Esc to close · Live /api/search index</span>
          <span>Supports exact IDs, pubkey prefixes, symbols &amp; tx hashes</span>
        </div>
      </div>
    </div>
  );
}
