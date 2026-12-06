"use client";

import { useEffect, useState } from "react";
import { CheckCircle2, Code2, FileCheck2, FileSearch, Play, Send } from "lucide-react";
import { formatTimestampMs, shortenHash } from "@/lib/format";
import { signProgramSubmissionClient } from "@/lib/client-crypto";
import { HashChip } from "./StatusBadge";
import type { BrowserSignerKey, ProgramDto } from "@/lib/types";

interface SandboxPanelProps {
  networkId: string;
  programs: ProgramDto[];
  focusId?: string | null;
  signerKeys: Record<string, BrowserSignerKey>;
  activeSignerId: string | null;
  onOpenWallets: () => void;
  onRefresh: () => Promise<void>;
  onNotify: (kind: "success" | "error", msg: string) => void;
}

const TEMPLATES: Record<string, { fileName: string; source: string }> = {
  workflow: {
    fileName: "workflow.vx",
    source: `space create AppSpace {
    name = "Application Space";
    visibility = "public";
}

region create AppRegion in "AppSpace" {
    name = "App Region";
    prefix = "APP";
    visibility = "public";
    section = 1;
}

query network;
verify proof network;`,
  },
  contract: {
    fileName: "escrow-contract.vx",
    source: `contract create EscrowContract {
    region = "AppRegion";
    escrow_mode = "deterministic";
    action settle(recipient="BeneficiaryWallet", amount=100);
    action release(memo="released");
}

query network;`,
  },
  vdxModule: {
    fileName: "governance-module.vdx",
    source: `module governance_policy {
    version = "1.0.0";
    deterministic = true;
}

space create PolicySpace {
    name = "Policy Space";
    visibility = "public";
}

verify proof network;`,
  },
  ghost: {
    fileName: "ghost-entity.vx",
    source: `// Parentless Ghost entities bind directly to Network scope
region create GhostRegion {
    name = "Ghost Region";
    prefix = "GHO";
    visibility = "private";
    section = 99;
    ghost = true;
}

query network;`,
  },
};

export function SandboxPanel({
  networkId,
  programs,
  focusId,
  signerKeys,
  activeSignerId,
  onOpenWallets,
  onRefresh,
  onNotify,
}: SandboxPanelProps) {
  const [fileName, setFileName] = useState("workflow.vx");
  const [sourceBytes, setSourceBytes] = useState(TEMPLATES.workflow.source);
  const [outputTitle, setOutputTitle] = useState("Compiler / AST Output");
  const [compileOutput, setCompileOutput] = useState<string>("");
  const [busyMode, setBusyMode] = useState<"parse" | "validate" | "compile" | "submit" | null>(null);
  const [selectedProgram, setSelectedProgram] = useState<ProgramDto | null>(null);

  useEffect(() => {
    if (focusId) {
      const match = programs.find((p) => p.program_id === focusId);
      if (match) setSelectedProgram(match);
    }
  }, [focusId, programs]);

  const activeSigner = activeSignerId ? signerKeys[activeSignerId] : null;
  const lineCount = sourceBytes.split("\n").length;

  function loadTemplate(key: keyof typeof TEMPLATES) {
    const tpl = TEMPLATES[key];
    setFileName(tpl.fileName);
    setSourceBytes(tpl.source);
    setCompileOutput("");
  }

  async function runLanguageStage(stage: "parse" | "validate" | "compile") {
    setBusyMode(stage);
    try {
      const res = await fetch("/api/sandbox", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          action: stage,
          file_name: fileName.trim() || "program.vx",
          source_bytes: sourceBytes,
          modules: {},
        }),
      });
      const data = (await res.json()) as {
        parsed?: unknown;
        validated?: unknown;
        compiled?: unknown;
        error?: string;
      };
      if (!res.ok) {
        setOutputTitle(`${stage.toUpperCase()} Error`);
        setCompileOutput(`${stage} Error: ${data.error ?? "Language engine rejected source"}`);
        onNotify("error", data.error ?? `Vector Language ${stage} failed`);
        return;
      }
      const payload =
        stage === "parse" ? data.parsed : stage === "validate" ? data.validated : data.compiled;
      setOutputTitle(`Rust Language Engine · ${stage.toUpperCase()}`);
      setCompileOutput(JSON.stringify(payload, null, 2));
      onNotify("success", `Passed ${stage} check via Rust vectorspace engine`);
    } catch (err) {
      const msg = err instanceof Error ? err.message : `${stage} request failed`;
      setCompileOutput(`${stage} Error: ${msg}`);
      onNotify("error", msg);
    } finally {
      setBusyMode(null);
    }
  }

  async function handleSubmitSignedProgram() {
    if (!activeSigner) {
      onNotify("error", "Unlock or generate an Ed25519 signer in Wallets before submitting a .vx/.vdx program.");
      onOpenWallets();
      return;
    }
    setBusyMode("submit");
    try {
      const signed = await signProgramSubmissionClient({
        privateKeyHex: activeSigner.private_key_hex,
        actorPubkey: activeSigner.public_key_hex,
        fileName: fileName.trim() || "program.vx",
        sourceBytes,
        modules: {},
        networkId,
        requestId: `vx_${Date.now()}`,
        nonce: Date.now(),
        executionParams: {},
      });
      const res = await fetch("/api/sandbox", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          action: "submit",
          ...signed,
        }),
      });
      const data = (await res.json()) as {
        submission?: unknown;
        error?: string;
      };
      if (!res.ok) {
        setOutputTitle("Submission Error");
        setCompileOutput(`Submission Error: ${data.error ?? "Program rejected"}`);
        onNotify("error", data.error ?? "Program submission failed");
        return;
      }
      setOutputTitle("Committed Program Receipt");
      setCompileOutput(JSON.stringify(data.submission, null, 2));
      await onRefresh();
      onNotify("success", `Signed program ${fileName} committed to Rust kernel`);
    } catch (err) {
      const msg = err instanceof Error ? err.message : "Program submission failed";
      setCompileOutput(`Submission Error: ${msg}`);
      onNotify("error", msg);
    } finally {
      setBusyMode(null);
    }
  }

  async function inspectProgram(prog: ProgramDto) {
    setSelectedProgram(prog);
    try {
      const res = await fetch(`/api/programs/${encodeURIComponent(prog.program_id)}`);
      if (res.ok) {
        const data = (await res.json()) as { program?: ProgramDto };
        if (data.program) setSelectedProgram(data.program);
      }
    } catch {
      // Keep local snapshot fallback
    }
  }

  return (
    <div className="grid grid-cols-1 gap-6 xl:grid-cols-2">
      <section className="flex flex-col border border-slate-200 bg-white">
        <div className="flex flex-wrap items-center justify-between gap-2 border-b border-slate-200 px-5 py-3.5">
          <div>
            <h2 className="text-sm font-semibold text-slate-900">
              Vector Language (.vx / .vdx) Workbench
            </h2>
            <p className="text-xs text-slate-500">
              Parse AST, semantically validate, compile, or sign &amp; execute against /v1/programs/submit
            </p>
          </div>
          <div className="flex flex-wrap items-center gap-1.5">
            <button
              type="button"
              onClick={() => loadTemplate("workflow")}
              className="border border-slate-200 bg-slate-50 px-2.5 py-1 text-xs font-medium text-slate-700 hover:bg-slate-100"
            >
              Space &amp; Region
            </button>
            <button
              type="button"
              onClick={() => loadTemplate("contract")}
              className="border border-slate-200 bg-slate-50 px-2.5 py-1 text-xs font-medium text-slate-700 hover:bg-slate-100"
            >
              vContract
            </button>
            <button
              type="button"
              onClick={() => loadTemplate("vdxModule")}
              className="border border-slate-200 bg-slate-50 px-2.5 py-1 text-xs font-medium text-slate-700 hover:bg-slate-100"
            >
              .vdx Module
            </button>
            <button
              type="button"
              onClick={() => loadTemplate("ghost")}
              className="border border-slate-200 bg-slate-50 px-2.5 py-1 text-xs font-medium text-slate-700 hover:bg-slate-100"
            >
              Ghost Entity
            </button>
          </div>
        </div>

        <div className="space-y-3 p-5 text-xs">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-2">
              <label className="font-medium text-slate-700">Filename:</label>
              <input
                type="text"
                value={fileName}
                onChange={(e) => setFileName(e.target.value)}
                className="border border-slate-300 px-2.5 py-1 font-mono text-xs focus:border-blue-600 focus:outline-none"
              />
              <span className="font-mono text-[11px] text-slate-400">
                {fileName.endsWith(".vdx") ? "VDX module" : "VX script"} · {lineCount} lines
              </span>
            </div>
            <div className="font-mono text-[11px] text-slate-500">
              Signer: {activeSigner ? activeSigner.label : "None unlocked"}
            </div>
          </div>

          <textarea
            value={sourceBytes}
            onChange={(e) => setSourceBytes(e.target.value)}
            rows={13}
            spellCheck={false}
            className="w-full border border-slate-300 bg-slate-950 p-3.5 font-mono text-xs leading-relaxed text-slate-100 focus:border-blue-600 focus:outline-none"
          />

          <div className="flex flex-wrap items-center justify-end gap-2">
            <button
              type="button"
              onClick={() => void runLanguageStage("parse")}
              disabled={busyMode !== null}
              className="inline-flex items-center gap-1.5 border border-slate-300 bg-white px-3 py-2 text-xs font-medium text-slate-800 hover:bg-slate-50 disabled:opacity-50"
            >
              <FileSearch className="h-3.5 w-3.5 text-slate-600" />
              {busyMode === "parse" ? "Parsing..." : "Parse AST"}
            </button>
            <button
              type="button"
              onClick={() => void runLanguageStage("validate")}
              disabled={busyMode !== null}
              className="inline-flex items-center gap-1.5 border border-slate-300 bg-white px-3 py-2 text-xs font-medium text-slate-800 hover:bg-slate-50 disabled:opacity-50"
            >
              <FileCheck2 className="h-3.5 w-3.5 text-emerald-600" />
              {busyMode === "validate" ? "Validating..." : "Validate"}
            </button>
            <button
              type="button"
              onClick={() => void runLanguageStage("compile")}
              disabled={busyMode !== null}
              className="inline-flex items-center gap-1.5 border border-slate-300 bg-white px-3 py-2 text-xs font-medium text-slate-800 hover:bg-slate-50 disabled:opacity-50"
            >
              <Code2 className="h-3.5 w-3.5 text-blue-600" />
              {busyMode === "compile" ? "Compiling..." : "Compile"}
            </button>
            <button
              type="button"
              onClick={() => void handleSubmitSignedProgram()}
              disabled={busyMode !== null}
              className="inline-flex items-center gap-1.5 bg-blue-600 px-4 py-2 text-xs font-medium text-white hover:bg-blue-700 disabled:opacity-50"
            >
              <Send className="h-3.5 w-3.5" />
              {busyMode === "submit" ? "Submitting..." : "Sign & Execute"}
            </button>
          </div>

          {compileOutput && (
            <div className="border border-slate-200">
              <div className="border-b border-slate-200 bg-slate-100 px-3 py-1.5 font-mono text-[10px] font-semibold uppercase tracking-wider text-slate-600">
                {outputTitle}
              </div>
              <pre className="max-h-64 overflow-auto bg-slate-50 p-3 font-mono text-[11px] text-slate-800">
                {compileOutput}
              </pre>
            </div>
          )}
        </div>
      </section>

      <section className="space-y-6">
        <div className="border border-slate-200 bg-white">
          <div className="flex items-center justify-between border-b border-slate-200 px-5 py-3.5">
            <div>
              <h3 className="text-sm font-semibold text-slate-900">
                Committed Network Programs ({programs.length})
              </h3>
              <p className="text-xs text-slate-500">
                Click any committed .vx / .vdx program to inspect resulting events and entities
              </p>
            </div>
            <Play className="h-4 w-4 text-slate-400" />
          </div>

          {programs.length === 0 ? (
            <div className="px-5 py-8 text-center text-xs text-slate-500">
              No Vector Language programs committed to this node yet.
            </div>
          ) : (
            <div className="divide-y divide-slate-100">
              {[...programs].reverse().map((prog) => {
                const selected = selectedProgram?.program_id === prog.program_id;
                return (
                  <div
                    key={prog.program_id}
                    onClick={() => void inspectProgram(prog)}
                    className={`cursor-pointer space-y-1.5 p-4 text-xs ${
                      selected ? "bg-blue-50/50" : "hover:bg-slate-50"
                    }`}
                  >
                    <div className="flex items-center justify-between">
                      <div className="flex items-center gap-1.5 font-mono font-semibold text-slate-900">
                        <CheckCircle2 className="h-3.5 w-3.5 text-emerald-600" />
                        <span>{prog.file_name}</span>
                        <span className="text-slate-400">· {prog.program_id}</span>
                      </div>
                      <span className="font-mono text-[11px] text-slate-500">
                        {prog.status} · {formatTimestampMs(prog.submitted_at_ms)}
                      </span>
                    </div>
                    <div className="font-mono text-[11px] text-slate-500">
                      source={shortenHash(prog.source_hash, 12, 8)} · events=
                      {prog.resulting_event_ids.length} · entities={prog.created_entities.length}
                    </div>
                    {prog.outputs.length > 0 && (
                      <pre className="max-h-28 overflow-auto border border-slate-100 bg-slate-50 p-2 font-mono text-[11px] text-slate-700">
                        {prog.outputs.join("\n")}
                      </pre>
                    )}
                    {prog.error_message && (
                      <div className="font-mono text-[11px] text-red-700">{prog.error_message}</div>
                    )}
                  </div>
                );
              })}
            </div>
          )}
        </div>

        {selectedProgram && (
          <div className="border border-slate-200 bg-white">
            <div className="border-b border-slate-200 px-5 py-3.5">
              <h3 className="text-sm font-semibold text-slate-900">
                Program Detail · {selectedProgram.file_name}
              </h3>
            </div>
            <div className="divide-y divide-slate-100 px-5 text-xs">
              <div className="flex justify-between py-2.5">
                <span className="text-slate-500">Program ID</span>
                <HashChip value={selectedProgram.program_id} full />
              </div>
              <div className="flex justify-between py-2.5">
                <span className="text-slate-500">Source Hash</span>
                <HashChip value={selectedProgram.source_hash} head={12} tail={8} />
              </div>
              <div className="flex justify-between py-2.5">
                <span className="text-slate-500">Compiled Program Hash</span>
                <HashChip value={selectedProgram.compiled_program_hash} head={12} tail={8} />
              </div>
              <div className="py-2.5">
                <div className="mb-1 text-slate-500">Created Entities &amp; Events</div>
                <pre className="max-h-40 overflow-auto border border-slate-200 bg-slate-50 p-2.5 font-mono text-[11px] text-slate-800">
                  {JSON.stringify(
                    {
                      created_entities: selectedProgram.created_entities,
                      resulting_event_ids: selectedProgram.resulting_event_ids,
                      outputs: selectedProgram.outputs,
                    },
                    null,
                    2,
                  )}
                </pre>
              </div>
            </div>
          </div>
        )}
      </section>
    </div>
  );
}
