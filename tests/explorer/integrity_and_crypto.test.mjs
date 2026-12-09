import assert from "node:assert/strict";
import test from "node:test";
import { readFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");

const {
  canonicalJsonBytes,
  canonicalTransferApprovalObject,
  blake3Hex,
  signEd25519,
  verifyEd25519,
  ClientIdentity,
} = await import(path.join(ROOT, "sdks/javascript/index.js"));

const { mapNetworkSnapshotToWorkbenchProps } = await import(
  path.join(ROOT, "app/lib/server/snapshot-mapper.ts")
);

const { verifyNetworkManifestDocument } = await import(
  path.join(ROOT, "app/lib/server/network-proxy.ts")
);
const nobleEd = await import("@noble/ed25519");
const { blake3 } = await import("@noble/hashes/blake3.js");

function sortedJson(value) {
  if (Array.isArray(value)) return value.map(sortedJson);
  if (value !== null && typeof value === "object") {
    return Object.fromEntries(Object.keys(value).sort().map(key => [key, sortedJson(value[key])]));
  }
  return value;
}
function canonicalBytes(value) {
  return new TextEncoder().encode(JSON.stringify(sortedJson(value)));
}
function toHex(bytes) {
  return Array.from(bytes, value => value.toString(16).padStart(2, "0")).join("");
}
function manifestHash(value) {
  return toHex(blake3(canonicalBytes(value)));
}


function buildValidExplorerSnapshot(overrides = {}) {
  const rootHash = "a".repeat(64);
  const replayHash = "b".repeat(64);
  const eventHistoryRoot = "c".repeat(64);
  const proposalDigest = "d".repeat(64);
  const evRegionHash = "e".repeat(64);
  const certId = "cert_0001";

  const base = {
    kernel_version: "vnetwork-node/0.2.0",
    protocol_version: "1.0.0",
    storage_engine: "redb+wal",
    state_root: rootHash,
    replay_hash: replayHash,
    event_history_root: eventHistoryRoot,
    status: {
      network_id: "vector-live-1",
      profile: "LIVE",
      node_id: "nod_alpha",
      kernel_version: "vnetwork-node/0.2.0",
      protocol_version: "1.0.0",
      storage_engine: "redb+wal",
      storage_ok: true,
      wal_consistency_ok: true,
      equivocation_store_ok: true,
      committed_events: 1,
      logical_clock: 1,
      state_root: rootHash,
      replay_hash: replayHash,
      event_history_root: eventHistoryRoot,
      active_signers: 4,
    },
    health: {
      healthy: true,
      ready: true,
      kernel_version: "vnetwork-node/0.2.0",
      protocol_version: "1.0.0",
      node_pubkey: "11".repeat(32),
      storage_ok: true,
      wal_consistency_ok: true,
      equivocation_store_ok: true,
      equivocation_count: 0,
      verification_status: "VERIFIED",
      key_storage_mode: "encrypted-file",
    },
    network_info: {
      kernel_version: "vnetwork-node/0.2.0",
      protocol_version: "1.0.0",
    },
    proofs: {
      network_id: "vector-live-1",
      protocol_version: "1.0.0",
      chain_valid: true,
      certified_event_count: 1,
      event_history_root: eventHistoryRoot,
      verification_status: "VERIFIED",
      certificate_verifications: [
        {
          certificate_id: certId,
          verification_status: "VERIFIED",
          event_hashes: [evRegionHash],
          ordered_event_ids: ["evt_reg_1"],
        },
      ],
    },
    replay: {
      valid: true,
      replayed_state_root: rootHash,
      live_state_root: rootHash,
      replayed_replay_hash: replayHash,
      live_replay_hash: replayHash,
      events_replayed: 1,
    },
    regions: [
      {
        region_id: "reg_atlas",
        space_id: "spc_atlas",
        name: "ATLAS",
        prefix: "ATL",
        title: "Atlas Region",
        visibility: "PUBLIC",
        section: 1,
        auth_ratio_bps: 900,
        creator_pubkey: "22".repeat(32),
        created_at_ms: 1_700_000_000_000,
        version: 1,
      },
    ],
    wallets: [
      {
        wallet_id: "wal_1",
        owner_pubkey: "22".repeat(32),
        name: "Alice",
        region_id: "reg_atlas",
        auth_ratio: 950,
        created_at_ms: 1_700_000_000_000,
      },
    ],
    tokens: [
      {
        token_id: "tok_vec",
        name: "Vector",
        symbol: "VEC",
        region_id: "reg_atlas",
        decimals: 8,
        max_supply: "10000",
        total_supply: "900",
        minted_supply: "1000",
        drain_bps: 100,
        creator_pubkey: "22".repeat(32),
        purpose: "Network utility",
        created_at_ms: 1_700_000_000_000,
        version: 1,
      },
    ],
    balances: [
      {
        token_id: "tok_vec",
        wallet_id: "wal_1",
        vector: { token: "700", auth_ratio_au: 950, energy: "100" },
        updated_at_ms: 1_700_000_000_000,
        version: 1,
      },
      {
        token_id: "tok_vec",
        wallet_id: "escrow::loan_1",
        vector: { token: "200", auth_ratio_au: 1000, energy: "0" },
        updated_at_ms: 1_700_000_000_000,
        version: 1,
      },
    ],
    supply_breakdowns: {
      tok_vec: {
        conserved: true,
        verification_status: "VERIFIED",
        verification_reason: null,
        circulating_and_escrow_total: "900",
        wallet_balances_total: "700",
        escrow_balances_total: "0",
        locked_collateral_total: "200",
        reserve_balances_total: "0",
        unknown_account_balances_total: "0",
        burned_supply: "100",
        drained_fees_total: "25",
      },
    },
    events: [
      {
        event_id: "evt_reg_1",
        parent_hashes: [],
        entity_kind: "region",
        entity_id: "reg_atlas",
        operation: "REGION_CREATE",
        actor_pubkey: "22".repeat(32),
        logical_clock: 1,
        timestamp_ms: 1_700_000_000_000,
        payload_hash: "f".repeat(64),
        event_hash: evRegionHash,
        auth_ratio: 900,
        signature: "33".repeat(64),
      },
    ],
    certificates: [
      {
        certificate_id: certId,
        height: 1,
        post_state_root: rootHash,
        proposal_digest: proposalDigest,
        event_hashes: [evRegionHash],
        finalized_at_ms: 1_700_000_000_001,
        supports: [],
      },
    ],
    consensus: {
      signers: [
        {
          signer_id: "val_1",
          signer_pubkey_hex: "44".repeat(32),
          weight: 100,
          active: true,
        },
      ],
      equivocation_count: 0,
    },
    equivocations: [],
  };

  return {
    reachable: true,
    endpoint: "http://127.0.0.1:8080",
    data: { ...base, ...overrides },
  };
}

test("Explorer verifies quorum-signed NetworkManifest against pinned network identity", async () => {
  const seeds = Array.from({ length: 4 }, (_, i) =>
    Uint8Array.from({ length: 32 }, (_, j) => (i * 41 + j + 1) & 0xff),
  );
  const publicKeys = await Promise.all(seeds.map(seed => nobleEd.getPublicKeyAsync(seed)));
  const signers = publicKeys.map((publicKey, index) => ({
    signer_id: "beta-signer-" + (index + 1),
    node_id: "beta-node-" + (index + 1),
    signer_pubkey_hex: toHex(publicKey),
    weight: 100,
    active: true,
    joined_epoch: 1,
  }));
  const now = Date.now();
  const manifest = {
    manifest_version: 2,
    profile: "BETA",
    network_id: "vector-beta-test",
    genesis_commitment: "ab".repeat(32),
    protocol_version: "vector-network/2.0.0",
    signer_epoch: 1,
    signer_set_hash: manifestHash(signers.slice().sort((a, b) => a.signer_id.localeCompare(b.signer_id))),
    quorum_threshold_bps: 6667,
    sequence: 1,
    previous_manifest_hash: null,
    issued_at_ms: now - 1000,
    expires_at_ms: now + 60 * 60 * 1000,
    rpc_endpoints: [
      {
        url: "https://rpc-beta.example.org",
        operator_id: "operator-beta",
        node_id: "rpc-node-beta",
        peer_id: "12D3KooWTestPeer",
      },
      {
        url: "https://rpc-beta-b.example.org",
        operator_id: "operator-beta-b",
        node_id: "rpc-node-beta-b",
        peer_id: "12D3KooWTestPeerB",
      },
    ],
    bootstrap_peers: [
      "/dns4/seed-a.example.org/tcp/7001/p2p/12D3KooWExample",
      "/dns4/seed-b.example.org/tcp/7001/p2p/12D3KooWExample2",
    ],
    signatures: [],
  };
  const payload = canonicalBytes({
    domain: "evechain/network-manifest/v2",
    manifest: { ...manifest, signatures: [] },
  });
  manifest.signatures = await Promise.all(seeds.slice(0, 3).map(async (seed, index) => ({
    signer_id: signers[index].signer_id,
    signature: toHex(await nobleEd.signAsync(payload, seed)),
  })));

  const keys = {
    EVECHAIN_BETA_EXPECTED_NETWORK_ID: manifest.network_id,
    EVECHAIN_BETA_EXPECTED_GENESIS_COMMITMENT: manifest.genesis_commitment,
    EVECHAIN_BETA_EXPECTED_PROTOCOL_VERSION: manifest.protocol_version,
    EVECHAIN_BETA_EXPECTED_SIGNER_EPOCH: "1",
    EVECHAIN_BETA_EXPECTED_MANIFEST_SEQUENCE: "1",
    EVECHAIN_BETA_TRUSTED_SIGNERS_JSON: JSON.stringify(signers),
    EVECHAIN_BETA_RPC_ALLOWED_HOSTS: "rpc-beta.example.org;rpc-beta-b.example.org",
  };
  const previous = {};
  for (const [name, value] of Object.entries(keys)) {
    previous[name] = process.env[name];
    process.env[name] = value;
  }
  try {
    const verified = await verifyNetworkManifestDocument(manifest, "BETA");
    assert.equal(verified.manifest.network_id, "vector-beta-test");
    assert.equal(verified.hash, manifestHash(manifest));
    const missingBootstrapPeers = { ...manifest, bootstrap_peers: [] };
    await assert.rejects(
      () => verifyNetworkManifestDocument(missingBootstrapPeers, "BETA"),
      /at least two independent bootstrap peers/,
    );
    const twin = { ...manifest, network_id: "vector-beta-twin" };
    await assert.rejects(() => verifyNetworkManifestDocument(twin, "BETA"));
    const badSignature = {
      ...manifest,
      signatures: manifest.signatures.map((entry, index) =>
        index === 0 ? { ...entry, signature: "00".repeat(64) } : entry,
      ),
    };
    await assert.rejects(() => verifyNetworkManifestDocument(badSignature, "BETA"));
  } finally {
    for (const name of Object.keys(keys)) {
      if (previous[name] === undefined) delete process.env[name];
      else process.env[name] = previous[name];
    }
  }
});

test("JavaScript SDK canonicalTransferApprovalObject includes domain and omits drain_bps", () => {
  const obj = canonicalTransferApprovalObject({
    networkId: "vector-sandbox-1",
    tokenId: "tok_demo",
    fromWalletId: "wal_a",
    toWalletId: "wal_b",
    amount: 1000,
  });
  assert.equal(obj.domain, "vnetwork/transfer-approval/v1");
  assert.equal("drain_bps" in obj, false);
  assert.equal(obj.amount, "1000");
});

test("JavaScript SDK rejects weak all-zero and identity Ed25519 public keys", () => {
  const msg = canonicalJsonBytes({ hello: "world" });
  assert.equal(verifyEd25519("00".repeat(32), msg, "00".repeat(64)), false);
  assert.equal(verifyEd25519("01" + "00".repeat(31), msg, "00".repeat(64)), false);
});

test("ClientIdentity produces distinct deterministic node_id and participant_id", () => {
  const seedA = "11".repeat(32);
  const seedB = "22".repeat(32);
  const id = ClientIdentity.fromKeys("parity-test", seedA, seedB);
  assert.ok(id.participant_id.startsWith("prt_"));
  assert.ok(id.node_id.startsWith("nod_"));
  assert.notEqual(id.participant_id, id.node_id);

  const payload = canonicalJsonBytes({ action: "test", count: 42 });
  const sig = signEd25519(seedA, payload);
  assert.equal(verifyEd25519(id.participant_key.public_key_hex, payload, sig), true);
  assert.equal(blake3Hex("").length, 64);
});

test("lib/client-crypto.ts uses vnetwork/transfer-approval/v1, omits drain_bps, and avoids broken randomSecretKey", () => {
  const src = readFileSync(path.join(ROOT, "app/lib/client-crypto.ts"), "utf8");
  assert.match(src, /DOM_TRANSFER_APPROVAL_V1\s*=\s*"vnetwork\/transfer-approval\/v1"/);
  assert.doesNotMatch(src, /drain_bps/);
  assert.doesNotMatch(src, /randomSecretKey/);
  assert.match(src, /ed\.utils\.randomPrivateKey\(\)/);
});

test("Explorer proxy & components contain zero fabricated verification claims or 200 bps fallbacks", () => {
  const proxySrc = readFileSync(path.join(ROOT, "app/lib/server/snapshot-mapper.ts"), "utf8");
  const formatSrc = readFileSync(path.join(ROOT, "app/lib/format.ts"), "utf8");
  const healthRouteSrc = readFileSync(path.join(ROOT, "app/src/app/api/health/route.ts"), "utf8");
  const replayRouteSrc = readFileSync(path.join(ROOT, "app/src/app/api/replay/route.ts"), "utf8");
  const tokensPanelSrc = readFileSync(path.join(ROOT, "app/components/TokensPanel.tsx"), "utf8");

  assert.doesNotMatch(proxySrc, /rust-wal-sqlite/);
  assert.doesNotMatch(proxySrc, /vector-network\/1\.0\.0/);
  assert.doesNotMatch(proxySrc, /db_integrity_ok:\s*true/);
  assert.doesNotMatch(proxySrc, /replay_verified:\s*Boolean\(replayHash\)/);

  assert.doesNotMatch(formatSrc, /baseBps\s*=\s*200/);
  assert.doesNotMatch(formatSrc, /authRatio\s*=\s*1000/);
  assert.doesNotMatch(tokensPanelSrc, /\?\?\s*200/);
  assert.doesNotMatch(tokensPanelSrc, /\?\?\s*1000/);

  assert.match(healthRouteSrc, /wal_consistency_ok/);
  assert.match(healthRouteSrc, /equivocation_store_ok/);
  assert.match(replayRouteSrc, /\/v1\/ledger\/replay/);
});

test("Explorer mapper: 1. valid certified snapshot returns VERIFIED and keeps burned_supply distinct from drained_fees", () => {
  const props = mapNetworkSnapshotToWorkbenchProps(buildValidExplorerSnapshot());
  assert.equal(props.initialStatus.verification_status, "VERIFIED");
  assert.equal(props.initialStatus.replay_status, "VERIFIED");
  assert.equal(props.initialStatus.replay_verified, true);
  assert.equal(props.initialStatus.kernel_version, "vnetwork-node/0.2.0");
  assert.equal(props.initialStatus.protocol_version, "1.0.0");
  assert.equal(props.initialEvents[0].certified, true);
  assert.equal(props.initialEvents[0].verification_status, "VERIFIED");
  assert.equal(props.initialSnapshots[0].verification_status, "VERIFIED");
  assert.equal(props.initialSnapshots[0].event_root, "c".repeat(64));
  assert.equal(props.initialSnapshots[0].proposal_digest, "d".repeat(64));
  assert.equal(props.initialTokens[0].burned_supply, "100");
  assert.equal(props.initialTokens[0].drained_fees_collected, "25");
  assert.equal(props.initialTokens[0].conservation.verification_status, "VERIFIED");
});

test("Explorer mapper: 2. invalid certificate marks snapshot & node status INVALID", () => {
  const snap = buildValidExplorerSnapshot();
  snap.data.proofs.chain_valid = false;
  snap.data.proofs.certificate_verifications[0].verification_status = "INVALID";
  const props = mapNetworkSnapshotToWorkbenchProps(snap);
  assert.equal(props.initialStatus.verification_status, "INVALID");
  assert.equal(props.initialSnapshots[0].verification_status, "INVALID");
  assert.equal(props.initialEvents[0].certified, false);
  assert.equal(props.initialEvents[0].verification_status, "INVALID");
});

test("Explorer mapper: 3. missing certificate verification yields UNVERIFIED (never VERIFIED)", () => {
  const snap = buildValidExplorerSnapshot();
  snap.data.proofs.certificate_verifications = [];
  const props = mapNetworkSnapshotToWorkbenchProps(snap);
  assert.equal(props.initialStatus.verification_status, "UNVERIFIED");
  assert.equal(props.initialSnapshots[0].verification_status, "UNVERIFIED");
  assert.equal(props.initialEvents[0].certified, false);
  assert.equal(props.initialEvents[0].verification_status, "UNVERIFIED");
});

test("Explorer mapper: 4. invalid signer signature (marked INVALID in certificate_verifications) rejects verification", () => {
  const snap = buildValidExplorerSnapshot();
  snap.data.proofs.certificate_verifications = [
    {
      certificate_id: "cert_0001",
      verification_status: "INVALID",
      verification_reason: "Invalid signer signature",
      event_hashes: ["e".repeat(64)],
      ordered_event_ids: ["evt_reg_1"],
    },
  ];
  const props = mapNetworkSnapshotToWorkbenchProps(snap);
  assert.equal(props.initialStatus.verification_status, "INVALID");
  assert.equal(props.initialSnapshots[0].verification_status, "INVALID");
  assert.equal(props.initialEvents[0].certified, false);
});

test("Explorer mapper: 5. insufficient quorum cannot be spoofed by non-empty supports array", () => {
  const snap = buildValidExplorerSnapshot();
  snap.data.certificates[0].supports = [
    { signer_id: "v1" },
    { signer_id: "v2" },
    { signer_id: "v3" },
  ];
  snap.data.proofs.chain_valid = false;
  snap.data.proofs.certificate_verifications = [
    {
      certificate_id: "cert_0001",
      verification_status: "INVALID",
      verification_reason: "Insufficient quorum weight",
      event_hashes: ["e".repeat(64)],
      ordered_event_ids: ["evt_reg_1"],
    },
  ];
  const props = mapNetworkSnapshotToWorkbenchProps(snap);
  assert.equal(props.initialStatus.verification_status, "INVALID");
  assert.equal(props.initialEvents[0].certified, false);
});

test("Explorer mapper: 6. incorrect network_id in proofs marks node status and replay INVALID", () => {
  const snap = buildValidExplorerSnapshot();
  snap.data.proofs.network_id = "rogue-beta-99";
  const props = mapNetworkSnapshotToWorkbenchProps(snap);
  assert.equal(props.initialStatus.replay_status, "INVALID");
  assert.equal(props.initialStatus.replay_verified, false);
  assert.equal(props.initialStatus.verification_status, "INVALID");
});

test("Explorer mapper: 7. mismatched state root rejects replay and overall status", () => {
  const snap = buildValidExplorerSnapshot();
  snap.data.replay.replayed_state_root = "9".repeat(64);
  const props = mapNetworkSnapshotToWorkbenchProps(snap);
  assert.equal(props.initialStatus.replay_status, "INVALID");
  assert.equal(props.initialStatus.replay_verified, false);
  assert.equal(props.initialStatus.verification_status, "INVALID");
});

test("Explorer mapper: 8. missing replay or proof report stays UNVERIFIED (never defaults verified)", () => {
  const noReplay = buildValidExplorerSnapshot({ replay: null });
  const propsNoReplay = mapNetworkSnapshotToWorkbenchProps(noReplay);
  assert.equal(propsNoReplay.initialStatus.replay_status, "UNVERIFIED");
  assert.equal(propsNoReplay.initialStatus.replay_verified, false);
  assert.equal(propsNoReplay.initialStatus.verification_status, "UNVERIFIED");

  const noProofs = buildValidExplorerSnapshot({ proofs: null });
  const propsNoProofs = mapNetworkSnapshotToWorkbenchProps(noProofs);
  assert.equal(propsNoProofs.initialStatus.replay_status, "UNVERIFIED");
  assert.equal(propsNoProofs.initialStatus.replay_verified, false);
  assert.equal(propsNoProofs.initialStatus.verification_status, "UNVERIFIED");
});

test("Explorer mapper: 9. partial balance dataset keeps token conservation UNVERIFIED", () => {
  const snap = buildValidExplorerSnapshot({ balances: null });
  const props = mapNetworkSnapshotToWorkbenchProps(snap);
  assert.equal(props.initialTokens[0].conservation.conserved, false);
  assert.equal(props.initialTokens[0].conservation.verification_status, "UNVERIFIED");
  assert.equal(props.initialStatus.verification_status, "UNVERIFIED");
});

test("Explorer mapper: 10. unknown account category prevents VERIFIED supply conservation", () => {
  const snap = buildValidExplorerSnapshot();
  snap.data.balances.push({
    token_id: "tok_vec",
    wallet_id: "shadow::unknown_bucket",
    vector: { token: "50", auth_ratio_au: 1000, energy: "0" },
    updated_at_ms: 1_700_000_000_000,
    version: 1,
  });
  snap.data.tokens[0].total_supply = "950";
  snap.data.supply_breakdowns.tok_vec.circulating_and_escrow_total = "950";
  snap.data.supply_breakdowns.tok_vec.unknown_account_balances_total = "50";
  const props = mapNetworkSnapshotToWorkbenchProps(snap);
  assert.equal(props.initialTokens[0].conservation.unknown_account_balances_total, "50");
  assert.equal(props.initialTokens[0].conservation.verification_status, "UNVERIFIED");
  assert.equal(props.initialStatus.verification_status, "UNVERIFIED");
});

test("Explorer mapper: 11. invalid event ancestry / failed chain marks status INVALID", () => {
  const snap = buildValidExplorerSnapshot();
  snap.data.proofs.chain_valid = false;
  snap.data.proofs_error = "Broken parent hash linkage at height 1";
  const props = mapNetworkSnapshotToWorkbenchProps(snap);
  assert.equal(props.initialStatus.verification_status, "INVALID");
  assert.equal(props.initialStatus.replay_status, "INVALID");
});

test("Explorer mapper: 12. missing region creation event yields null hashes & preserves honest null metadata", () => {
  const snap = buildValidExplorerSnapshot();
  delete snap.data.kernel_version;
  delete snap.data.status.kernel_version;
  delete snap.data.health.kernel_version;
  delete snap.data.network_info.kernel_version;
  delete snap.data.regions[0].section;
  delete snap.data.wallets[0].auth_ratio;
  delete snap.data.balances[0].vector.auth_ratio_au;
  snap.data.events = [
    {
      event_id: "evt_unrelated",
      parent_hashes: [],
      entity_kind: "token",
      entity_id: "tok_vec",
      operation: "TOKEN_CREATE",
      actor_pubkey: "22".repeat(32),
      logical_clock: 1,
      timestamp_ms: 1_700_000_000_000,
      payload_hash: "f".repeat(64),
      event_hash: "7".repeat(64),
    },
  ];
  const props = mapNetworkSnapshotToWorkbenchProps(snap);
  assert.equal(props.initialStatus.kernel_version, "unknown");
  assert.equal(props.initialRegions[0].section, null);
  assert.equal(props.initialRegions[0].trigger_event_hash, null);
  assert.equal(props.initialRegions[0].creation_proof_hash, null);
  assert.equal(props.initialWallets[0].auth_ratio, null);
  assert.equal(props.initialEvents[0].auth_ratio, null);
  assert.equal(props.initialEvents[0].signature, null);
  assert.equal(props.initialEvents[0].entity_kind, "token");
  assert.equal(props.initialEvents[0].region_id, "");
});

test("Explorer mapper: 13. disconnected status uses UNAVAILABLE (never UNKNOWN/PENDING)", () => {
  const props = mapNetworkSnapshotToWorkbenchProps({
    reachable: false,
    endpoint: "http://127.0.0.1:8080",
    data: null,
  });
  assert.equal(props.initialStatus.verification_status, "UNAVAILABLE");
  assert.equal(props.initialStatus.replay_status, "UNAVAILABLE");
  assert.notEqual(props.initialStatus.verification_status, "UNKNOWN");
  assert.notEqual(props.initialStatus.replay_status, "PENDING");
});

test("Explorer mapper: 14. Ghost custody balances & extended network entities map cleanly", () => {
  const snap = buildValidExplorerSnapshot();
  snap.data.spaces = [
    {
      space_id: "spc_atlas",
      name: "Atlas",
      visibility: "PUBLIC",
      ghost: false,
      owner_pubkey: "22".repeat(32),
      created_at_ms: 1_700_000_000_000,
      version: 1,
      metadata: {},
    },
  ];
  snap.data.balances.push({
    token_id: "tok_vec",
    wallet_id: "ghost_custody::tok_vec",
    vector: { token: "50", auth_ratio_au: 1000, energy: "0" },
    updated_at_ms: 1_700_000_000_000,
    version: 1,
  });
  snap.data.tokens[0].total_supply = "950";
  snap.data.supply_breakdowns.tok_vec.circulating_and_escrow_total = "950";
  snap.data.supply_breakdowns.tok_vec.ghost_custody_balances_total = "50";
  snap.data.contracts = [
    {
      contract_id: "cnt_1",
      name: "Escrow",
      region_id: "reg_atlas",
      creator_pubkey: "22".repeat(32),
      execution_count: 2,
      active: true,
      created_at_ms: 1_700_000_000_000,
      version: 2,
    },
  ];
  snap.data.loans = [
    {
      loan_id: "ln_1",
      name: "Bridge Loan",
      token_id: "tok_vec",
      lender_wallet_id: "wal_1",
      borrower_wallet_id: "wal_2",
      principal: "500",
      collateral_locked: "100",
      repaid_amount: "250",
      interest_bps: 150,
      status: "ACTIVE",
      created_at_ms: 1_700_000_000_000,
      version: 2,
    },
  ];
  snap.data.ghost_assessment = {
    network_id: "vector-live-1",
    total_ghost_entities: 1,
    ghost_spaces: [],
    ghost_regions: [],
    parentless_regions: [],
    ghost_wallets: [],
    parentless_wallets: [],
    ghost_tokens: ["tok_vec"],
    parentless_tokens: ["tok_vec"],
    risk_flags: ["GHOST_CUSTODY_PRESENT"],
    ghost_ledger_commitment: "8".repeat(64),
  };
  snap.data.proofs.hierarchy_commitments = {
    network_commitment: "1".repeat(64),
    ghost_commitment: "8".repeat(64),
    space_commitments: { spc_atlas: "2".repeat(64) },
    region_commitments: { reg_atlas: "3".repeat(64) },
    wallet_commitments: { wal_1: "4".repeat(64) },
    token_commitments: { tok_vec: "5".repeat(64) },
  };

  const props = mapNetworkSnapshotToWorkbenchProps(snap);
  assert.equal(props.initialTokens[0].conservation.ghost_custody_balances_total, "50");
  assert.equal(props.initialTokens[0].conservation.unknown_account_balances_total, "0");
  assert.equal(props.initialTokens[0].conservation.verification_status, "VERIFIED");
  assert.equal(props.initialSpaces.length, 1);
  assert.equal(props.initialContracts[0].contract_id, "cnt_1");
  assert.equal(props.initialLoans[0].loan_id, "ln_1");
  assert.equal(props.ghostAssessment?.total_ghost_entities, 1);
  assert.equal(props.hierarchyCommitments?.space_commitments.spc_atlas, "2".repeat(64));
});

test("Client crypto recursively sorts arrays of objects and signs Rust SignedTransactionEnvelope", async () => {
  const {
    sortJsonValueClient,
    signTransactionEnvelopeClient,
    blake3HexClient,
    derivePublicKeyFromPrivateHex,
  } = await import(path.join(ROOT, "app/lib/client-crypto.ts"));
  const sorted = sortJsonValueClient({
    arr: [{ z: 1, a: 2 }, { b: { d: 4, c: 3 } }],
    k: 1,
  });
  assert.equal(
    JSON.stringify(sorted),
    '{"arr":[{"a":2,"z":1},{"b":{"c":3,"d":4}}],"k":1}',
  );

  const seed = "11".repeat(32);
  const pub = await derivePublicKeyFromPrivateHex(seed);
  const op = {
    op: "CreateContract",
    payload: { name: "Demo", region_id: "reg_1", rules: { b: 2, a: 1 }, actions: [{ z: 9, a: 1 }] },
  };
  const env = await signTransactionEnvelopeClient({
    privateKeyHex: seed,
    actorPubkey: pub,
    networkId: "vector-sandbox-1",
    requestId: "req_test_1",
    nonce: 7,
    timestampMs: 1_700_000_000_000,
    operation: op,
  });
  const payloadHash = blake3HexClient(JSON.stringify(sortJsonValueClient(op)));
  const expectedBytes = Buffer.from(
    JSON.stringify({
      actor_pubkey: pub,
      network_id: "vector-sandbox-1",
      nonce: 7,
      payload_hash: payloadHash,
      request_id: "req_test_1",
      timestamp_ms: 1_700_000_000_000,
    }),
    "utf8",
  );
  assert.equal(verifyEd25519(pub, expectedBytes, env.signature), true);
});

test("Public Explorer write APIs are disabled while admin status remains protected", () => {
  const adminStatusSrc = readFileSync(path.join(ROOT, "app/src/app/api/admin/status/route.ts"), "utf8");
  const backupSrc = readFileSync(path.join(ROOT, "app/src/app/api/backup/route.ts"), "utf8");
  const nodesConnectSrc = readFileSync(path.join(ROOT, "app/src/app/api/nodes/connect/route.ts"), "utf8");
  const recordsSrc = readFileSync(path.join(ROOT, "app/src/app/api/records/route.ts"), "utf8");
  const walletTxSrc = readFileSync(path.join(ROOT, "app/src/app/api/wallets/[id]/transactions/route.ts"), "utf8");
  const tokensPanelSrc = readFileSync(path.join(ROOT, "app/components/TokensPanel.tsx"), "utf8");
  const disabledRoutes = [
    "app/src/app/api/tokens/burn/route.ts",
    "app/src/app/api/tokens/transfer/route.ts",
    "app/src/app/api/tokens/transport/route.ts",
    "app/src/app/api/vectors/action/route.ts",
    "app/src/app/api/web4/operations/route.ts",
  ].map((route) => readFileSync(path.join(ROOT, route), "utf8"));
  const readOnlyRoutes = [
    "app/src/app/api/consensus/route.ts",
    "app/src/app/api/contracts/route.ts",
    "app/src/app/api/loans/route.ts",
    "app/src/app/api/tokens/route.ts",
    "app/src/app/api/regions/route.ts",
    "app/src/app/api/wallets/route.ts",
    "app/src/app/api/sandbox/route.ts",
  ].map((route) => readFileSync(path.join(ROOT, route), "utf8"));

  assert.match(adminStatusSrc, /requireAdminToken/);
  for (const source of [backupSrc, nodesConnectSrc, ...disabledRoutes]) {
    assert.match(source, /READ_ONLY_EXPLORER/);
    assert.match(source, /status:\s*405/);
  }
  for (const source of readOnlyRoutes) {
    assert.doesNotMatch(source, /export\s+async\s+function\s+POST/);
  }
  assert.match(recordsSrc, /\.events/);
  assert.match(walletTxSrc, /\.events/);
  assert.doesNotMatch(tokensPanelSrc, /\/api\/tokens\/transport/);
});

test("Client crypto canonicalWeb4ReadBytesClient matches Rust web4_read_signing_bytes and signs validly", async () => {
  const {
    DOM_WEB4_READ_V1,
    canonicalWeb4ReadBytesClient,
    signWeb4ReadRequestClient,
    derivePublicKeyFromPrivateHex,
  } = await import(path.join(ROOT, "app/lib/client-crypto.ts"));

  assert.equal(DOM_WEB4_READ_V1, "vnetwork/web4/read/v1");
  const seed = "33".repeat(32);
  const pub = await derivePublicKeyFromPrivateHex(seed);
  const bytes = canonicalWeb4ReadBytesClient({
    networkId: "evechain-main-1",
    actorPubkey: pub,
    resourceKind: "ENTITY",
    resourceId: "ent_alpha",
    timestampMs: 1_700_000_123_456,
  });
  const expectedJson = JSON.stringify({
    actor_pubkey: pub,
    domain: "vnetwork/web4/read/v1",
    network_id: "evechain-main-1",
    resource_scope: {
      resource_id: "ent_alpha",
      resource_kind: "ENTITY",
    },
    timestamp_ms: 1_700_000_123_456,
  });
  assert.equal(Buffer.from(bytes).toString("utf8"), expectedJson);

  const req = await signWeb4ReadRequestClient({
    privateKeyHex: seed,
    actorPubkey: pub,
    networkId: "evechain-main-1",
    resourceKind: "ENTITY",
    resourceId: "ent_alpha",
    timestampMs: 1_700_000_123_456,
  });
  assert.equal(verifyEd25519(pub, bytes, req.signature), true);
});

test("Explorer mapper: 15. maps Rust ParticipantRecord, NodeRecord, ConnectedPeers, ConsensusSummary & TokenVector", () => {
  const snap = buildValidExplorerSnapshot();
  snap.data.status.height = 12;
  snap.data.status.epoch = 2;
  snap.data.status.current_round = 3;
  snap.data.status.quorum_threshold_bps = 6667;
  snap.data.status.required_quorum_weight = 67;
  snap.data.status.total_signer_weight = 100;
  snap.data.participants = [
    {
      participant_id: "prt_alice",
      public_key_hex: "22".repeat(32),
      display_name: "Alice Validator",
      node_id: "nod_alpha",
      node_kind: "VALIDATOR",
      status: "ACTIVE",
      signer_eligible: true,
      joined_at_ms: 1_700_000_000_000,
      scope: {
        grants: [
          { level: "NETWORK", target_id: null, granted_by: "genesis", granted_at_ms: 1_700_000_000_000, revoked: false },
        ],
      },
    },
  ];
  snap.data.nodes = [
    {
      node_id: "nod_alpha",
      node_pubkey_hex: "11".repeat(32),
      participant_id: "prt_alice",
      node_kind: "VALIDATOR",
      advertised_addresses: ["/ip4/127.0.0.1/tcp/7001"],
      protocol_version: "1.0.0",
      sync_height: 12,
      healthy: true,
      signer_eligible: true,
      scopes: ["NETWORK"],
      joined_at_ms: 1_700_000_000_000,
      last_seen_ms: 1_700_000_050_000,
    },
  ];
  snap.data.peers = {
    connected_p2p_peers: [
      {
        peer_id: "12D3KooWPeerAlpha",
        node_id: "nod_beta",
        addresses: ["/ip4/10.0.0.2/tcp/7001"],
        sync_height: 12,
        agent_version: "evechain/1.0",
        connected: true,
        last_seen_ms: 1_700_000_050_000,
      },
    ],
    local_node: {
      node_id: "nod_alpha",
      peer_id: "12D3KooWLocalAlpha",
      node_kind: "VALIDATOR",
      listen_addresses: ["/ip4/0.0.0.0/tcp/7001"],
      height: 12,
    },
  };
  snap.data.wallets[0].authorized_keys = [
    {
      public_key_hex: "55".repeat(32),
      role: "TRADER",
      permissions: ["TRANSFER"],
      allowed_token_ids: ["tok_vec"],
      max_amount_per_op: "100",
      revoked: false,
      added_by: "22".repeat(32),
      added_at_ms: 1_700_000_010_000,
    },
  ];

  const props = mapNetworkSnapshotToWorkbenchProps(snap);
  assert.equal(props.initialParticipants[0].identity_pubkey, "22".repeat(32));
  assert.equal(props.initialParticipants[0].scopes.length, 1);
  assert.equal(props.initialParticipants[0].active, true);
  assert.equal(props.initialNodes[0].listen_addr, "/ip4/127.0.0.1/tcp/7001");
  assert.equal(props.initialNodes[0].sync_height, 12);
  assert.equal(props.initialPeers?.length, 1);
  assert.equal(props.localNodePeer?.peer_id, "12D3KooWLocalAlpha");
  assert.equal(props.consensusSummary?.height, 12);
  assert.equal(props.initialWallets[0].authorized_keys?.length, 1);
  assert.deepEqual(props.initialTokens[0].balances[0].vector, {
    token: "700",
    auth_ratio_au: 950,
    energy: "100",
  });
});

test("Eve branding separation preserves AtlasWorkbench component while removing visible Atlas strings", () => {
  const workbenchSrc = readFileSync(path.join(ROOT, "app/components/AtlasWorkbench.tsx"), "utf8");
  const dagSrc = readFileSync(path.join(ROOT, "app/components/DagInspectorPanel.tsx"), "utf8");
  assert.match(workbenchSrc, /export function AtlasWorkbench/);
  assert.doesNotMatch(workbenchSrc, /ATLAS VECTOR NETWORK/);
  assert.doesNotMatch(workbenchSrc, /Atlas Workbench/);
  assert.doesNotMatch(dagSrc, /ATLAS_ADMIN_TOKEN/);
  assert.doesNotMatch(dagSrc, /atlas-backup\.db/);
});


