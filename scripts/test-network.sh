#!/usr/bin/env bash
set -euo pipefail

export PATH="/root/.cargo/bin:/usr/local/go/bin:$PATH"
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

AUTO_TEMP_DIR=""
if [[ -z "${SANDBOX_DIR:-}" ]]; then
  AUTO_TEMP_DIR="$(mktemp -d "${TMPDIR:-/tmp}/evechain-acceptance-XXXXXX")"
  SANDBOX_DIR="$AUTO_TEMP_DIR"
else
  if [[ -L "$SANDBOX_DIR" || "$SANDBOX_DIR" == *".."* ]]; then
    echo "Refusing symlinked or traversal SANDBOX_DIR: '$SANDBOX_DIR'" >&2
    exit 1
  fi
  if [[ -d "$SANDBOX_DIR" && ! -f "$SANDBOX_DIR/.evechain-sandbox-owner" && ! -f "$SANDBOX_DIR/.evechain-sandbox-marker" ]]; then
    echo "Refusing to reuse existing non-sandbox directory '$SANDBOX_DIR' without .evechain-sandbox-owner." >&2
    exit 1
  fi
fi
export SANDBOX_DIR
export EVECHAIN_ID="${EVECHAIN_ID:-vector-sandbox-1}"
CLI_HOME="$(mktemp -d "${TMPDIR:-/tmp}/evechain-cli-XXXXXX")"
export EVECHAIN_CLI_PASSPHRASE="${EVECHAIN_CLI_PASSPHRASE:-$(python3 -c 'import secrets; print(secrets.token_urlsafe(24))')}"
export EVECHAIN_KEY_PASSPHRASE="${EVECHAIN_KEY_PASSPHRASE:-$(python3 -c 'import secrets; print(secrets.token_urlsafe(24))')}"

PAUSED_NODE_PIDS=()
PAUSED_NODE_CONFIGS=()

pause_verified_node() {
  local node_idx="$1"
  local pidfile="$SANDBOX_DIR/node${node_idx}/node.pid"
  local cfg="$SANDBOX_DIR/node${node_idx}/node.toml"
  [[ -f "$pidfile" ]] || { echo "Missing PID file for node $node_idx" >&2; return 1; }
  local pid cmdline
  pid="$(tr -d '[:space:]' < "$pidfile" || true)"
  if [[ ! "$pid" =~ ^[0-9]+$ ]] || ! kill -0 "$pid" 2>/dev/null; then
    echo "Node $node_idx is not running; cannot pause it" >&2
    return 1
  fi
  if [[ -r "/proc/${pid}/cmdline" ]]; then
    cmdline="$(tr '\0' ' ' < "/proc/${pid}/cmdline" 2>/dev/null || true)"
  else
    cmdline="$(ps -p "$pid" -o args= 2>/dev/null || true)"
  fi
  if [[ "$cmdline" != *"evechain-node"* || "$cmdline" != *"$cfg"* ]]; then
    echo "Refusing to pause PID $pid: it is not the expected node $node_idx process" >&2
    return 1
  fi
  kill -STOP "$pid"
  PAUSED_NODE_PIDS+=("$pid")
  PAUSED_NODE_CONFIGS+=("$cfg")
  echo "Paused node $node_idx (pid $pid) without closing its P2P connection."
}

resume_verified_node() {
  local node_idx="$1"
  local pidfile="$SANDBOX_DIR/node${node_idx}/node.pid"
  local cfg="$SANDBOX_DIR/node${node_idx}/node.toml"
  [[ -f "$pidfile" ]] || { echo "Missing PID file for paused node $node_idx" >&2; return 1; }
  local pid cmdline
  pid="$(tr -d '[:space:]' < "$pidfile" || true)"
  if [[ ! "$pid" =~ ^[0-9]+$ ]] || ! kill -0 "$pid" 2>/dev/null; then
    echo "Paused node $node_idx no longer has its original process" >&2
    return 1
  fi
  if [[ -r "/proc/${pid}/cmdline" ]]; then
    cmdline="$(tr '\0' ' ' < "/proc/${pid}/cmdline" 2>/dev/null || true)"
  else
    cmdline="$(ps -p "$pid" -o args= 2>/dev/null || true)"
  fi
  if [[ "$cmdline" != *"evechain-node"* || "$cmdline" != *"$cfg"* ]]; then
    echo "Refusing to resume PID $pid: it is not the expected node $node_idx process" >&2
    return 1
  fi
  kill -CONT "$pid"
  local -a remaining_pids=() remaining_configs=()
  local index paused_pid paused_cfg
  for index in "${!PAUSED_NODE_PIDS[@]}"; do
    paused_pid="${PAUSED_NODE_PIDS[$index]}"
    paused_cfg="${PAUSED_NODE_CONFIGS[$index]}"
    if [[ "$paused_pid" != "$pid" ]]; then
      remaining_pids+=("$paused_pid")
      remaining_configs+=("$paused_cfg")
    fi
  done
  PAUSED_NODE_PIDS=("${remaining_pids[@]}")
  PAUSED_NODE_CONFIGS=("${remaining_configs[@]}")
  echo "Resumed node $node_idx (pid $pid)."
}

resume_all_paused_nodes() {
  local index pid cfg cmdline
  for index in "${!PAUSED_NODE_PIDS[@]}"; do
    pid="${PAUSED_NODE_PIDS[$index]}"
    cfg="${PAUSED_NODE_CONFIGS[$index]}"
    [[ "$pid" =~ ^[0-9]+$ ]] || continue
    kill -0 "$pid" 2>/dev/null || continue
    if [[ -r "/proc/${pid}/cmdline" ]]; then
      cmdline="$(tr '\0' ' ' < "/proc/${pid}/cmdline" 2>/dev/null || true)"
    else
      cmdline="$(ps -p "$pid" -o args= 2>/dev/null || true)"
    fi
    if [[ "$cmdline" == *"evechain-node"* && "$cmdline" == *"$cfg"* ]]; then
      kill -CONT "$pid" 2>/dev/null || true
    else
      echo "Refusing cleanup resume for PID $pid: node identity no longer matches $cfg" >&2
    fi
  done
  PAUSED_NODE_PIDS=()
  PAUSED_NODE_CONFIGS=()
}

gossip_metric_total() {
  python3 - "$@" <<'PY'
import sys
import urllib.request

metric = sys.argv[1]
node_indices = sys.argv[2:]
total = 0
for index in node_indices:
    endpoint = f"http://127.0.0.1:{18080 + int(index)}/metrics"
    with urllib.request.urlopen(endpoint, timeout=5) as response:
        body = response.read().decode("utf-8")
    for line in body.splitlines():
        if line.startswith(metric + "{"):
            total += int(line.rsplit(None, 1)[1])
            break
print(total)
PY
}

stop_verified_node() {
  local node_idx="$1"
  local pidfile="$SANDBOX_DIR/node${node_idx}/node.pid"
  local cfg="$SANDBOX_DIR/node${node_idx}/node.toml"
  [[ -f "$pidfile" ]] || return 0
  local pid
  pid="$(tr -d '[:space:]' < "$pidfile" || true)"
  if [[ "$pid" =~ ^[0-9]+$ ]] && kill -0 "$pid" 2>/dev/null; then
    local cmdline=""
    if [[ -r "/proc/${pid}/cmdline" ]]; then
      cmdline="$(tr '\0' ' ' < "/proc/${pid}/cmdline" 2>/dev/null || true)"
    else
      cmdline="$(ps -p "$pid" -o args= 2>/dev/null || true)"
    fi
    if [[ "$cmdline" == *"evechain-node"* && "$cmdline" == *"$cfg"* ]]; then
      kill -TERM "$pid" 2>/dev/null || true
      for _ in $(seq 1 50); do
        kill -0 "$pid" 2>/dev/null || break
        sleep 0.1
      done
      if kill -0 "$pid" 2>/dev/null; then
        kill -KILL "$pid" 2>/dev/null || true
      fi
    fi
  fi
  rm -f "$pidfile" "$SANDBOX_DIR/node${node_idx}/node.meta"
}

cleanup() {
  local exit_code="${1:-0}"
  # A failed acceptance step must never leave a deliberately paused node stopped.
  resume_all_paused_nodes
  if [[ "$exit_code" -ne 0 ]]; then
    echo "Acceptance scenario failed; collecting signer/proposal diagnostics before cleanup..." >&2
    for i in 1 2 3 4; do
      local node_log="$SANDBOX_DIR/node$i/node.log"
      if [[ -f "$node_log" ]]; then
        echo "----- node $i consensus/gossip diagnostics -----" >&2
        grep -E "rejected invalid proposal|rejected proposal registration|failed or refused self-support|rejected incoming support|rejected invalid gossip before propagation|rejected malformed gossip|unbound peer identity|rejected direct proposal relay|direct gossip relay was rejected|disconnecting peer|direct gossip outbox is full|failed to create or broadcast round-change Support|consensus round advanced" "$node_log" | tail -n 80 >&2 || true
      fi
    done
  fi
  echo "Stopping sandbox nodes..."
  # Early failures can occur before sandbox-up creates its ownership marker.
  # Only invoke the guarded shutdown script after this run initialized the directory.
  if [[ -d "$SANDBOX_DIR" ]] &&
    { [[ -f "$SANDBOX_DIR/.evechain-sandbox-owner" ]] || [[ -f "$SANDBOX_DIR/.evechain-sandbox-marker" ]]; }; then
    bash "$ROOT/scripts/sandbox-down.sh" || true
  fi
  if [[ -n "$CLI_HOME" && ! -L "$CLI_HOME" && "$CLI_HOME" == "${TMPDIR:-/tmp}/evechain-cli-"* && -d "$CLI_HOME" ]]; then
    rm -rf -- "$CLI_HOME"
  fi
  if [[ -n "$AUTO_TEMP_DIR" && ! -L "$AUTO_TEMP_DIR" && "$AUTO_TEMP_DIR" == "${TMPDIR:-/tmp}/evechain-acceptance-"* && -d "$AUTO_TEMP_DIR" ]]; then
    rm -rf -- "$AUTO_TEMP_DIR"
  fi
}
trap 'cleanup "$?"' EXIT

echo "=================================================================="
echo "STEP 1: Cargo workspace unit & integration tests"
echo "=================================================================="
cargo test --workspace --all-features --manifest-path "$ROOT/Cargo.toml"

echo "=================================================================="
echo "STEP 2: Cross-language cryptographic & canonical parity (5 SDKs)"
echo "=================================================================="
bash "$ROOT/tests/cross_language/run_parity.sh"
bash "$ROOT/tests/e2e/script_safety.test.sh"

echo "=================================================================="
echo "STEP 3: Compile check all 16 .vx / .vdx language examples"
echo "=================================================================="
cargo build -q -p evechain-cli -p evechain-node --manifest-path "$ROOT/Cargo.toml"
VN_BIN="$ROOT/target/debug/eve"
NODE_BIN="$ROOT/target/debug/evechain-node"
for f in "$ROOT"/examples/vector-language/*.vx "$ROOT"/examples/vector-language/*.vdx; do
  "$VN_BIN" language compile "$f" >/dev/null
  echo "  OK compiled $(basename "$f")"
done

echo "=================================================================="
echo "STEP 4: Boot 4 real persistent libp2p signer nodes"
echo "=================================================================="
SANDBOX_CLEAN=0 EVECHAIN_CONSENSUS_TIMEOUT_MS=30000 bash "$ROOT/scripts/sandbox-up.sh"

N1_PEERS="$(curl -fsS http://127.0.0.1:18081/healthz | python3 -c 'import sys,json; d=json.load(sys.stdin); assert d["healthy"] and d["storage_ok"] and d["wal_consistency_ok"] and d["equivocation_store_ok"] and d["equivocation_count"] == 0; print(d["connected_peers"])')"
echo "Node 1 connected libp2p peers: $N1_PEERS"
if [[ "$N1_PEERS" -lt 3 ]]; then
  echo "Expected >= 3 connected peers on Node 1, got $N1_PEERS" >&2
  exit 1
fi

echo "=================================================================="
echo "STEP 5: CLI join + authorized ATLAS bootstrap + complete .vx/.vdx workflow"
echo "=================================================================="
HOME="$CLI_HOME" "$VN_BIN" identity create --name "cli-acceptance-user" >/dev/null
CLI_PARTICIPANT_PUBKEY="$(
  HOME="$CLI_HOME" "$VN_BIN" identity show |
    python3 -c 'import json,sys; print(json.load(sys.stdin)["participant_pubkey"])'
)"
if [[ -z "$CLI_PARTICIPANT_PUBKEY" ]]; then
  echo "CLI identity metadata did not contain participant_pubkey." >&2
  exit 1
fi

CLI_AUTH_FILE="$SANDBOX_DIR/cli-genesis-scope-authorizations-$BASHPID.json"
EVECHAIN_KEY_PASSPHRASE="$EVECHAIN_KEY_PASSPHRASE" \
  cargo run --quiet --manifest-path "$ROOT/Cargo.toml" -p evechain-core \
    --example genesis_join_authorizations -- \
    "$SANDBOX_DIR/genesis.json" \
    "$SANDBOX_DIR/node1/signer.key.json" \
    "$CLI_PARTICIPANT_PUBKEY" \
    "$CLI_AUTH_FILE"

HOME="$CLI_HOME" "$VN_BIN" connect --network "$EVECHAIN_ID" --endpoint http://127.0.0.1:18081 >/dev/null
HOME="$CLI_HOME" "$VN_BIN" join \
  --scope NETWORK --scope SPACE --scope REGION --scope WALLET --scope TOKEN \
  --auth-file "$CLI_AUTH_FILE" >/dev/null

BOOTSTRAP_SUBMISSION="$SANDBOX_DIR/bootstrap-atlas-submission.json"
HOME="$CLI_HOME" "$VN_BIN" program submit "$ROOT/examples/vector-language/bootstrap-atlas.vx" > "$BOOTSTRAP_SUBMISSION"
python3 - "$BOOTSTRAP_SUBMISSION" <<'PY'
import json, sys
with open(sys.argv[1], encoding="utf-8") as source:
    submission = json.load(source)
assert submission.get("status") == "COMMITTED", "ATLAS bootstrap did not commit: " + repr(submission)
assert submission.get("consensus_certificate"), "ATLAS bootstrap missing quorum certificate"
assert submission.get("final_state_root"), "ATLAS bootstrap missing final state root"
assert submission.get("resulting_event_ids"), "ATLAS bootstrap missing committed event IDs"
print("ATLAS bootstrap committed with a verified quorum certificate:", submission["program_id"])
PY

WORKFLOW_SUBMISSION="$SANDBOX_DIR/complete-workflow-submission.json"
HOME="$CLI_HOME" "$VN_BIN" program submit "$ROOT/examples/vector-language/complete-network-workflow.vx" > "$WORKFLOW_SUBMISSION"
python3 - "$WORKFLOW_SUBMISSION" <<'PY'
import json, sys
with open(sys.argv[1], encoding="utf-8") as source:
    submission = json.load(source)
assert submission.get("status") == "COMMITTED", "complete .vx/.vdx workflow did not commit: " + repr(submission)
assert submission.get("consensus_certificate"), "complete workflow missing quorum certificate"
assert submission.get("final_state_root"), "complete workflow missing final state root"
assert submission.get("resulting_event_ids"), "complete workflow missing committed event IDs"
print("Complete .vx/.vdx workflow committed:", submission["program_id"])
PY

HOME="$CLI_HOME" "$VN_BIN" ledger verify | python3 -c 'import sys,json; d=json.load(sys.stdin); assert d["chain_valid"] is True; print("CLI ledger proof verified:", d["event_count"], "events, state_root=", d["state_root"])'
HOME="$CLI_HOME" "$VN_BIN" ledger replay | python3 -c 'import sys,json; d=json.load(sys.stdin); assert d["valid"] is True; print("CLI ledger replay verified:", d["replayed_state_root"])'

echo "STEP 6: Run ALL 5 live SDKs (Rust, JS, TS, Python, Go)"
echo "=================================================================="
# Send all five SDKs through node 2 while signer_1 on node 1 is the
# round-1 proposer. The SDK workflows must succeed through the public RPC
# request-forwarding path without pinning an application to a signer endpoint.
EVECHAIN_ENDPOINT=http://127.0.0.1:18081 \
EVECHAIN_WRITE_ENDPOINT=http://127.0.0.1:18082 \
EVECHAIN_ENDPOINT_2=http://127.0.0.1:18082 \
EVECHAIN_ENDPOINT_3=http://127.0.0.1:18083 \
EVECHAIN_NETWORK_ID="$EVECHAIN_ID" \
bash "$ROOT/scripts/test-all-sdks.sh"

echo "Checking cross-node state convergence across all 4 nodes..."
python3 - <<'PY'
import json, urllib.request

roots = {}
heights = {}
for i in range(1, 5):
    url = f"http://127.0.0.1:{18080+i}/v1/network/status"
    data = json.loads(urllib.request.urlopen(url).read().decode())
    roots[i] = data["state_root"]
    heights[i] = data["height"]
    proofs = json.loads(urllib.request.urlopen(f"http://127.0.0.1:{18080+i}/v1/ledger/proofs").read().decode())
    assert proofs["chain_valid"] is True, f"node {i} invalid proof chain"
print("Node heights:", heights)
print("Node state_roots:", set(roots.values()))
assert len(set(heights.values())) == 1, f"Height mismatch across nodes: {heights}"
assert len(set(roots.values())) == 1, f"State root mismatch across nodes: {roots}"
print("All 4 nodes converged at height", heights[1], "with identical state_root", roots[1])
PY

echo "=================================================================="
echo "STEP 7: Atomic rollback + hostile security rejection checks"
echo "=================================================================="
EVECHAIN_ENDPOINT=http://127.0.0.1:18081 EVECHAIN_ID="$EVECHAIN_ID" \
python3 - "$CLI_HOME" "$VN_BIN" "$SANDBOX_DIR" <<'PY'
import json, os, pathlib, subprocess, sys, urllib.error, urllib.request

cli_home, vn_bin, sandbox_dir = sys.argv[1:4]
endpoint = os.environ["EVECHAIN_ENDPOINT"]
network_id = os.environ["EVECHAIN_ID"]

def get_json(path):
    with urllib.request.urlopen(endpoint + path, timeout=15) as response:
        return json.loads(response.read().decode("utf-8"))

before = get_json("/v1/network/status")
rollback_source = """\
space create AtomicRollbackSpace { name = "Atomic Rollback Candidate"; visibility = "public"; }
region create AtomicRollbackRegion in "MISSING_ROLLBACK_SPACE" {
    name = "Atomic Rollback Region";
    prefix = "RBK";
    title = "Must not be committed";
    visibility = "public";
    section = 1;
}
"""
source_path = pathlib.Path(sandbox_dir) / "acceptance-atomic-rollback.vx"
source_path.write_text(rollback_source, encoding="utf-8")

env = os.environ.copy()
env["HOME"] = cli_home
result = subprocess.run(
    [vn_bin, "program", "submit", str(source_path)],
    capture_output=True,
    text=True,
    env=env,
    check=False,
)
try:
    submission = json.loads(result.stdout)
except json.JSONDecodeError as error:
    raise AssertionError(
        "CLI did not return its machine-readable failed-program report. "
        "exit=" + str(result.returncode)
        + ", stdout=" + repr(result.stdout)
        + ", stderr=" + repr(result.stderr)
    ) from error

assert submission.get("status") == "FAILED", (
    "operation 0 must execute in staged state and operation 1 must fail as FAILED, "
    "not be rejected before execution: " + repr(submission)
)
assert submission.get("failed_operation_index") == 1, (
    "expected operation index 1 to fail after the first staged operation: " + repr(submission)
)
assert result.returncode != 0, "vn program submit must return non-zero for a non-COMMITTED program"
assert "did not commit" in result.stderr.lower(), "missing CLI non-commit diagnostic: " + repr(result.stderr)

after = get_json("/v1/network/status")
assert after["height"] == before["height"], (
    "failed program changed committed height from " + str(before["height"]) + " to " + str(after["height"])
)
assert after["state_root"] == before["state_root"], (
    "failed program changed committed state root from " + str(before["state_root"]) + " to " + str(after["state_root"])
)
print(
    "Verified atomic rollback: first operation staged, second failed, CLI exited non-zero, "
    "and height/state_root remained unchanged."
)

ident_payload = {
    "file_name": "tamper.vx",
    "source_bytes": 'space create TamperSpace { visibility = "public" }',
    "modules": {},
    "actor_pubkey": "",
    "network_id": network_id,
    "request_id": "req_tamper_001",
    "nonce": 999,
    "signature": "00" * 64,
    "execution_params": {},
}
sys.path.insert(0, "sdks/python")
from evechain_sdk import ClientIdentity, EvechainClient

ident = ClientIdentity.generate("security-verifier")
client = EvechainClient(endpoint, ident, expected_network_id=network_id)
client.connect()
client.join(["NETWORK"])
ident_payload["actor_pubkey"] = ident.participant_key.public_key_hex

request = urllib.request.Request(
    endpoint + "/v1/programs/submit",
    data=json.dumps(ident_payload).encode("utf-8"),
    headers={"Content-Type": "application/json"},
    method="POST",
)
try:
    urllib.request.urlopen(request, timeout=15)
    raise AssertionError("tampered program signature was accepted")
except urllib.error.HTTPError as error:
    assert error.code in (400, 401, 403), "unexpected HTTP status for tampered signature: " + str(error.code)
    print("Verified tampered program signature rejected with HTTP", error.code)
PY

echo "STEP 8: BFT Fault Tolerance (3/4 commits, 2/4 cannot commit)"
echo "=================================================================="
stop_verified_node 4

cat > "$SANDBOX_DIR/bft-3-of-4.vx" <<'VX'
space create BftSurvivesSpace { name = "BFT With 3 of 4"; visibility = "public"; }
VX
BFT_SUCCESS_JSON="$SANDBOX_DIR/bft-3-of-4.json"
HOME="$CLI_HOME" "$VN_BIN" program submit "$SANDBOX_DIR/bft-3-of-4.vx" > "$BFT_SUCCESS_JSON"
python3 - "$BFT_SUCCESS_JSON" <<'PY'
import json, sys
with open(sys.argv[1], encoding="utf-8") as source:
    submission = json.load(source)
assert submission.get("status") == "COMMITTED", "3/4 supporting weight should commit: " + repr(submission)
assert submission.get("consensus_certificate"), "3/4 commit missing quorum certificate"
assert submission.get("final_state_root"), "3/4 commit missing final state root"
assert submission.get("resulting_event_ids"), "3/4 commit missing committed event IDs"
print("3/4 BFT quorum committed an authorized state transition:", submission["program_id"])
PY

stop_verified_node 3

PRE_FAULT_STATE="$(curl -fsS http://127.0.0.1:18081/v1/network/status)"
PRE_FAULT_CONS="$(curl -fsS http://127.0.0.1:18081/v1/consensus/status)"

cat > "$SANDBOX_DIR/bft-2-of-4-must-reject.vx" <<'VX'
space create MinorityMustNotCommit { name = "BFT Without Quorum"; visibility = "public"; }
VX
BFT_FAILURE_JSON="$SANDBOX_DIR/bft-2-of-4.json"
set +e
HOME="$CLI_HOME" "$VN_BIN" program submit "$SANDBOX_DIR/bft-2-of-4-must-reject.vx" > "$BFT_FAILURE_JSON" 2> "$SANDBOX_DIR/bft-2-of-4.stderr"
BFT_EXIT=$?
set -e

python3 - "$BFT_FAILURE_JSON" "$SANDBOX_DIR/bft-2-of-4.stderr" "$BFT_EXIT" <<'PY'
import json, pathlib, re, sys
report_path, stderr_path, exit_code = sys.argv[1], sys.argv[2], int(sys.argv[3])
stdout = pathlib.Path(report_path).read_text(encoding="utf-8")
stderr = pathlib.Path(stderr_path).read_text(encoding="utf-8")
try:
    submission = json.loads(stdout)
except json.JSONDecodeError:
    submission = None

if submission is not None:
    status = submission.get("status", "")
    detail = str(submission.get("error_message") or "")
    assert status != "COMMITTED", "2/4 minority unexpectedly committed: " + repr(submission)
    assert not submission.get("consensus_certificate"), "2/4 minority received a quorum certificate"
    if status != "AWAITING_CONSENSUS":
        assert re.search(
            r"quorum|insufficient.*support|consensus.*timeout|timeout.*consensus|no.*certificate|finality",
            detail,
            re.I,
        ), "2/4 request failed for a non-consensus reason: " + repr(submission)
else:
    detail = stdout + "\n" + stderr
    assert re.search(
        r"quorum|insufficient.*support|consensus.*timeout|timeout.*consensus|no.*certificate|finality",
        detail,
        re.I,
    ), "2/4 request failed without a quorum/finality diagnostic"

assert exit_code != 0, "vn program submit must fail when 2/4 cannot produce a quorum certificate"
print("2/4 minority was refused for lack of consensus; no committed result or QC.")
PY

POST_FAULT_STATE="$(curl -fsS http://127.0.0.1:18081/v1/network/status)"
POST_FAULT_CONS="$(curl -fsS http://127.0.0.1:18081/v1/consensus/status)"
python3 - "$PRE_FAULT_STATE" "$POST_FAULT_STATE" "$PRE_FAULT_CONS" "$POST_FAULT_CONS" <<'PY'
import json, sys
pre, post, pre_c, post_c = [json.loads(value) for value in sys.argv[1:5]]
assert pre["height"] == post["height"], "height changed under 2/4 minority"
assert pre["state_root"] == post["state_root"], "state root changed under 2/4 minority"
assert pre_c["certificate_count"] == post_c["certificate_count"], "certificate count changed under 2/4 minority"
print("Verified 2/4 preserved height, state_root and certificate count:", post["height"], post["state_root"])
PY

echo "STEP 9: Restart Node 3 & Node 4 -> WAL Recovery + P2P Sync Catch-up"
echo "=================================================================="
for i in 3 4; do
  cfg_path="$SANDBOX_DIR/node$i/node.toml"
  EVECHAIN_CONSENSUS_TIMEOUT_MS=30000 \
  EVECHAIN_KEY_PASSPHRASE="$EVECHAIN_KEY_PASSPHRASE" \
    "$NODE_BIN" \
    --config "$cfg_path" \
    --genesis-file "$SANDBOX_DIR/genesis.json" \
    run >> "$SANDBOX_DIR/node$i/node.log" 2>&1 &
  pid=$!
  echo "$pid" > "$SANDBOX_DIR/node$i/node.pid"
  cat > "$SANDBOX_DIR/node$i/node.meta" <<EOF
pid=${pid}
binary=${NODE_BIN}
config=${cfg_path}
sandbox_dir=${SANDBOX_DIR}
EOF
done

for i in 3 4; do
  api_port=$((18080 + i))
  for _ in $(seq 1 40); do
    if curl -fsS "http://127.0.0.1:$api_port/healthz" >/dev/null 2>&1; then
      break
    fi
    sleep 0.25
  done
done

python3 - <<'PY'
import json, time, urllib.request

for attempt in range(60):
    statuses = {}
    for i in range(1, 5):
        statuses[i] = json.loads(urllib.request.urlopen(f"http://127.0.0.1:{18080+i}/v1/network/status").read().decode())
    heights = {i: statuses[i]["height"] for i in range(1, 5)}
    roots = {i: statuses[i]["state_root"] for i in range(1, 5)}
    if len(set(heights.values())) == 1 and len(set(roots.values())) == 1:
        print("Full cluster recovered & synchronized over P2P:", heights, roots[1])
        break
    time.sleep(0.25)
else:
    raise SystemExit(f"Nodes failed to converge after restart: heights={heights}, roots={roots}")

for i in range(1, 5):
    proofs = json.loads(urllib.request.urlopen(f"http://127.0.0.1:{18080+i}/v1/ledger/proofs").read().decode())
    assert proofs["chain_valid"] is True, f"node {i} invalid proof chain after recovery"
    equivs = json.loads(urllib.request.urlopen(f"http://127.0.0.1:{18080+i}/v1/consensus/equivocations").read().decode())
    assert equivs.get("count", len(equivs.get("equivocations", []))) == 0, f"unexpected equivocations on node {i}"
PY

# The 2-of-4 refusal above is expected to leave durable COMMIT votes at
# height H+1 / round 1 on the two signers that were online. Those signers
# must never sign a different proposal in that same slot. After the stopped
# signers restart and import the durable ROUND_CHANGE supports, wait for a
# genuine 3-of-4 view change before submitting any new proposal at this height.
# Otherwise the next proposal can only collect the two restarted signers'
# votes and will correctly time out at supports=2/4.
python3 - <<'PY'
import json, time, urllib.request

urls = {i: f"http://127.0.0.1:{18080+i}" for i in (1, 2, 3, 4)}
deadline = time.monotonic() + 90
last = {}
while time.monotonic() < deadline:
    try:
        last = {}
        for i, endpoint in urls.items():
            consensus = json.loads(
                urllib.request.urlopen(endpoint + "/v1/consensus/status", timeout=5).read().decode()
            )
            network = json.loads(
                urllib.request.urlopen(endpoint + "/v1/network/status", timeout=5).read().decode()
            )
            last[i] = {
                "height": network["height"],
                "state_root": network["state_root"],
                "round": consensus["current_round"],
                "proposer": consensus["expected_proposer_signer_id"],
            }
        heights = {v["height"] for v in last.values()}
        roots = {v["state_root"] for v in last.values()}
        if (
            len(heights) == 1
            and len(roots) == 1
            and all(v["round"] == 2 and v["proposer"] == "signer_2" for v in last.values())
        ):
            print(
                "Recovered the full cluster into round 2 through a quorum-backed "
                "round change; height=" + str(next(iter(heights)))
                + ", state_root=" + next(iter(roots))
            )
            break
    except Exception:
        pass
    time.sleep(0.25)
else:
    raise SystemExit(
        "three-of-four round-change recovery did not converge before the next proposal; "
        "last node views=" + repr(last)
    )
PY

echo "=================================================================="
echo "STEP 10: Round-change failover when the scheduled signer is offline"
echo "=================================================================="
# The 2-of-4 refusal scenario above may legitimately advance the view
# while waiting for a proposal timeout. Normalize the test onto a fresh
# committed height before testing proposer failover: discover the current
# scheduled proposer, commit one ordinary transition through that signer,
# then wait until every node has reset to round 1 at the same height/root.
cat > "$SANDBOX_DIR/failover-round-reset.vx" <<'VX'
space create FailoverRoundReset { name = "Failover Round Reset"; visibility = "public"; }
VX
python3 - <<'PY' > "$SANDBOX_DIR/failover-reset-endpoint"
import json
import time
import urllib.request

base = {i: f"http://127.0.0.1:{18080+i}" for i in (1, 2, 3, 4)}
deadline = time.monotonic() + 45
last = {}
while time.monotonic() < deadline:
    try:
        last = {}
        for i, endpoint in base.items():
            consensus = json.loads(
                urllib.request.urlopen(endpoint + "/v1/consensus/status", timeout=5).read().decode()
            )
            network = json.loads(
                urllib.request.urlopen(endpoint + "/v1/network/status", timeout=5).read().decode()
            )
            last[i] = {
                "height": network["height"],
                "state_root": network["state_root"],
                "round": consensus["current_round"],
                "proposer": consensus["expected_proposer_signer_id"],
            }
        views = {(v["height"], v["round"], v["proposer"]) for v in last.values()}
        roots = {v["state_root"] for v in last.values()}
        if len(views) == 1 and len(roots) == 1:
            height, round_number, proposer = next(iter(views))
            if proposer in {"signer_1", "signer_2", "signer_3", "signer_4"}:
                index = int(proposer.rsplit("_", 1)[1])
                print(base[index])
                print(
                    f"Before failover baseline: height={height}, round={round_number}, "
                    f"scheduled_proposer={proposer}",
                    file=__import__("sys").stderr,
                )
                break
    except Exception:
        pass
    time.sleep(0.25)
else:
    raise SystemExit(f"four nodes did not converge to one consensus view before failover: {last!r}")
PY
RESET_ENDPOINT="$(cat "$SANDBOX_DIR/failover-reset-endpoint")"
HOME="$CLI_HOME" "$VN_BIN" connect --network "$EVECHAIN_ID" --endpoint "$RESET_ENDPOINT" >/dev/null
ROUND_RESET_COMMIT="$SANDBOX_DIR/failover-round-reset-commit.json"
HOME="$CLI_HOME" "$VN_BIN" program submit "$SANDBOX_DIR/failover-round-reset.vx" > "$ROUND_RESET_COMMIT"
python3 - "$ROUND_RESET_COMMIT" <<'PY'
import json, sys
with open(sys.argv[1], encoding="utf-8") as source:
    submission = json.load(source)
assert submission.get("status") == "COMMITTED", "could not establish fresh failover test height: " + repr(submission)
assert submission.get("consensus_certificate"), "round-reset transition missing quorum certificate"
print("Committed fresh-height round reset with a verified quorum certificate.")
PY
python3 - <<'PY'
import json, time, urllib.request

urls = {i: f"http://127.0.0.1:{18080+i}" for i in (1, 2, 3, 4)}
deadline = time.monotonic() + 45
last = {}
while time.monotonic() < deadline:
    try:
        last = {}
        for i, endpoint in urls.items():
            consensus = json.loads(
                urllib.request.urlopen(endpoint + "/v1/consensus/status", timeout=5).read().decode()
            )
            network = json.loads(
                urllib.request.urlopen(endpoint + "/v1/network/status", timeout=5).read().decode()
            )
            last[i] = {
                "height": network["height"],
                "state_root": network["state_root"],
                "round": consensus["current_round"],
                "proposer": consensus["expected_proposer_signer_id"],
            }
        heights = {v["height"] for v in last.values()}
        roots = {v["state_root"] for v in last.values()}
        if (
            len(heights) == 1
            and len(roots) == 1
            and all(v["round"] == 1 and v["proposer"] == "signer_1" for v in last.values())
        ):
            print(
                f"Fresh failover baseline converged at height {next(iter(heights))}, round 1."
            )
            break
    except Exception:
        pass
    time.sleep(0.25)
else:
    raise SystemExit(f"four nodes did not reset to round 1 after the preparation commit: {last!r}")
PY

# Signer 1 is scheduled for round 1. Stop it, then discover a live
# non-proposer endpoint from the running nodes instead of assuming API port
# numbers map permanently to signer IDs.
stop_verified_node 1
cat > "$SANDBOX_DIR/signer-failover.vx" <<'VX'
space create SignerFailoverSpace { name = "Signer Failover Recovery"; visibility = "public"; }
VX
python3 - <<'PY' > "$SANDBOX_DIR/failover-trigger-endpoint"
import json, time, urllib.request

base = {i: f"http://127.0.0.1:{18080+i}" for i in (2, 3, 4)}
deadline = time.monotonic() + 30
last = {}
while time.monotonic() < deadline:
    try:
        last = {}
        for i, endpoint in base.items():
            info = json.loads(urllib.request.urlopen(endpoint + "/v1/network/info", timeout=5).read().decode())
            status = json.loads(urllib.request.urlopen(endpoint + "/v1/consensus/status", timeout=5).read().decode())
            last[i] = (endpoint, info.get("signer_id"), status)
        eligible = [
            (endpoint, signer_id)
            for endpoint, signer_id, status in last.values()
            if signer_id
            and status.get("current_round") == 1
            and status.get("expected_proposer_signer_id") == "signer_1"
            and signer_id != "signer_1"
        ]
        if eligible:
            endpoint, signer_id = sorted(eligible)[0]
            print(endpoint)
            print(f"Using live non-proposer trigger endpoint {endpoint} (local_signer_id={signer_id}).", file=__import__("sys").stderr)
            break
    except Exception:
        pass
    time.sleep(0.25)
else:
    raise SystemExit(f"no live non-proposer endpoint found after signer_1 stopped: {last!r}")
PY
FAILOVER_TRIGGER_ENDPOINT="$(cat "$SANDBOX_DIR/failover-trigger-endpoint")"
python3 - "$FAILOVER_TRIGGER_ENDPOINT" <<'PY'
import json, sys, urllib.request
endpoint = sys.argv[1].rstrip("/")
info = json.loads(urllib.request.urlopen(endpoint + "/v1/network/info", timeout=5).read().decode())
status = json.loads(urllib.request.urlopen(endpoint + "/v1/consensus/status", timeout=5).read().decode())
assert status["current_round"] == 1, f"trigger endpoint is not in round 1: {status!r}"
assert info.get("signer_id") != status.get("expected_proposer_signer_id"), (
    f"trigger endpoint is unexpectedly the scheduled proposer: info={info!r}, status={status!r}"
)
print(
    f"Failover trigger endpoint verified: {endpoint} hosts {info.get('signer_id')}; "
    f"round 1 proposer is {status.get('expected_proposer_signer_id')}."
)
PY
EVECHAIN_ENDPOINT="$FAILOVER_TRIGGER_ENDPOINT" HOME="$CLI_HOME" "$VN_BIN" connect --network "$EVECHAIN_ID" --endpoint "$FAILOVER_TRIGGER_ENDPOINT" >/dev/null
set +e
EVECHAIN_ENDPOINT="$FAILOVER_TRIGGER_ENDPOINT" HOME="$CLI_HOME" "$VN_BIN" program submit "$SANDBOX_DIR/signer-failover.vx" --endpoint "$FAILOVER_TRIGGER_ENDPOINT" \
  > "$SANDBOX_DIR/signer-failover-first.stdout" \
  2> "$SANDBOX_DIR/signer-failover-first.stderr"
FAILOVER_FIRST_EXIT=$?
set -e
if [[ "$FAILOVER_FIRST_EXIT" -eq 0 ]]; then
  echo "A non-scheduled signer unexpectedly accepted a round-1 proposal." >&2
  exit 1
fi
python3 - <<'PY' > "$SANDBOX_DIR/failover-elected-endpoint"
import json, time, urllib.request

base = {i: f"http://127.0.0.1:{18080+i}" for i in (2, 3, 4)}
# A round change requires quorum-backed signed Supports. Allow two bounded
# timeout cycles for the three surviving signers to exchange those Supports.
deadline = time.monotonic() + 90
last = {}
while time.monotonic() < deadline:
    try:
        last = {}
        for i, endpoint in base.items():
            info = json.loads(urllib.request.urlopen(endpoint + "/v1/network/info", timeout=5).read().decode())
            status = json.loads(urllib.request.urlopen(endpoint + "/v1/consensus/status", timeout=5).read().decode())
            last[i] = {
                "endpoint": endpoint,
                "local_signer_id": info.get("signer_id"),
                "round": status.get("current_round"),
                "proposer": status.get("expected_proposer_signer_id"),
            }
        proposers = {v["proposer"] for v in last.values()}
        rounds = {v["round"] for v in last.values()}
        if len(proposers) == 1 and rounds == {2}:
            elected = next(iter(proposers))
            candidates = [v for v in last.values() if v["local_signer_id"] == elected]
            if candidates:
                chosen = candidates[0]
                print(chosen["endpoint"])
                print(
                    f"Three available signers reached round 2; elected={elected}, "
                    f"target_endpoint={chosen['endpoint']}, local_signer_id={chosen['local_signer_id']}.",
                    file=__import__("sys").stderr,
                )
                break
    except Exception:
        pass
    time.sleep(0.25)
else:
    raise SystemExit(
        "available signers did not converge on round 2 or no API endpoint hosted the elected signer: "
        + repr(last)
    )
PY
FAILOVER_SUBMIT_ENDPOINT="$(cat "$SANDBOX_DIR/failover-elected-endpoint")"
python3 - "$FAILOVER_SUBMIT_ENDPOINT" <<'PY'
import json, sys, urllib.request
endpoint = sys.argv[1].rstrip("/")
info = json.loads(urllib.request.urlopen(endpoint + "/v1/network/info", timeout=5).read().decode())
status = json.loads(urllib.request.urlopen(endpoint + "/v1/consensus/status", timeout=5).read().decode())
assert status.get("current_round") == 2, f"target endpoint is not in round 2: {status!r}"
assert info.get("signer_id") == status.get("expected_proposer_signer_id"), (
    f"target endpoint does not host the elected proposer: info={info!r}, status={status!r}"
)
print(
    f"Failover target verified: endpoint={endpoint}, local_signer={info.get('signer_id')}, "
    f"round={status.get('current_round')}."
)
PY
echo "Submitting round-2 failover program explicitly to $FAILOVER_SUBMIT_ENDPOINT"
EVECHAIN_ENDPOINT="$FAILOVER_SUBMIT_ENDPOINT" HOME="$CLI_HOME" "$VN_BIN" connect --network "$EVECHAIN_ID" --endpoint "$FAILOVER_SUBMIT_ENDPOINT" >/dev/null

FAILOVER_COMMIT="$SANDBOX_DIR/signer-failover-commit.json"
set +e
EVECHAIN_ENDPOINT="$FAILOVER_SUBMIT_ENDPOINT" HOME="$CLI_HOME" "$VN_BIN" program submit "$SANDBOX_DIR/signer-failover.vx" --endpoint "$FAILOVER_SUBMIT_ENDPOINT" \
  > "$FAILOVER_COMMIT" \
  2> "$SANDBOX_DIR/signer-failover-commit.stderr"
FAILOVER_COMMIT_EXIT=$?
set -e
if [[ "$FAILOVER_COMMIT_EXIT" -ne 0 ]]; then
  echo "Round-2 failover submission failed (exit=$FAILOVER_COMMIT_EXIT); collecting signer diagnostics before cleanup." >&2
  for i in 2 3 4; do
    echo "----- signer_$i consensus/status -----" >&2
    curl -fsS "http://127.0.0.1:$((18080+i))/v1/consensus/status" >&2 || true
    echo >&2
    echo "----- signer_$i recent node log -----" >&2
    tail -n 180 "$SANDBOX_DIR/node$i/node.log" >&2 || true
  done
  echo "----- failover CLI stderr -----" >&2
  cat "$SANDBOX_DIR/signer-failover-commit.stderr" >&2
  echo "----- failover CLI stdout -----" >&2
  cat "$FAILOVER_COMMIT" >&2
  exit "$FAILOVER_COMMIT_EXIT"
fi
python3 - "$FAILOVER_COMMIT" <<'PY'
import json, sys
with open(sys.argv[1], encoding="utf-8") as source:
    submission = json.load(source)
assert submission.get("status") == "COMMITTED", "round-2 signer failover did not commit: " + repr(submission)
assert submission.get("consensus_certificate"), "round-2 failover commit missing quorum certificate"
assert submission.get("final_state_root"), "round-2 failover commit missing final state root"
print("Round-2 signer failover committed with a verified quorum certificate.")
PY

# Restart signer 1 and verify that it recovers its WAL and catches up from the
# three live peers without changing the finalized state.
cfg_path="$SANDBOX_DIR/node1/node.toml"
EVECHAIN_CONSENSUS_TIMEOUT_MS=30000 \
EVECHAIN_KEY_PASSPHRASE="$EVECHAIN_KEY_PASSPHRASE" \
  "$NODE_BIN" \
  --config "$cfg_path" \
  --genesis-file "$SANDBOX_DIR/genesis.json" \
  run >> "$SANDBOX_DIR/node1/node.log" 2>&1 &
pid=$!
echo "$pid" > "$SANDBOX_DIR/node1/node.pid"
cat > "$SANDBOX_DIR/node1/node.meta" <<EOF
pid=${pid}
binary=${NODE_BIN}
config=${cfg_path}
sandbox_dir=${SANDBOX_DIR}
EOF
for _ in $(seq 1 80); do
  if curl -fsS "http://127.0.0.1:18081/healthz" >/dev/null 2>&1; then
    break
  fi
  sleep 0.25
done
python3 - <<'PY'
import json, time, urllib.request

for attempt in range(120):
    statuses = {}
    for i in range(1, 5):
        statuses[i] = json.loads(
            urllib.request.urlopen(f"http://127.0.0.1:{18080+i}/v1/network/status", timeout=5).read().decode()
        )
    heights = {i: statuses[i]["height"] for i in range(1, 5)}
    roots = {i: statuses[i]["state_root"] for i in range(1, 5)}
    if len(set(heights.values())) == 1 and len(set(roots.values())) == 1:
        break
    time.sleep(0.25)
else:
    raise SystemExit(f"Recovered signer did not catch up after failover: heights={heights}, roots={roots}")
for i in range(1, 5):
    proofs = json.loads(
        urllib.request.urlopen(f"http://127.0.0.1:{18080+i}/v1/ledger/proofs", timeout=5).read().decode()
    )
    assert proofs["chain_valid"] is True, f"node {i} has invalid proofs after signer failover"
print("Recovered signer_1 caught up; all four nodes have identical height and state root.")
PY

echo "=================================================================="
echo "STEP 11: Direct gossip retry after a peer stops responding"
echo "=================================================================="
PROPOSER_SIGNER="$(curl -fsS http://127.0.0.1:18081/v1/consensus/status | python3 -c 'import json,sys; print(json.load(sys.stdin)["expected_proposer_signer_id"])')"
FAULT_NODE=""
for candidate in 4 3 2 1; do
  if [[ "signer_${candidate}" != "$PROPOSER_SIGNER" ]]; then
    FAULT_NODE="$candidate"
    break
  fi
done
if [[ -z "$FAULT_NODE" ]]; then
  echo "Could not select a non-proposer peer for the gossip retry test." >&2
  exit 1
fi
ACTIVE_NODES=()
for candidate in 1 2 3 4; do
  [[ "$candidate" == "$FAULT_NODE" ]] || ACTIVE_NODES+=("$candidate")
done
RETRIES_BEFORE="$(gossip_metric_total evechain_gossip_messages_retried "${ACTIVE_NODES[@]}")"
DEAD_LETTERS_BEFORE="$(gossip_metric_total evechain_gossip_messages_dead_lettered "${ACTIVE_NODES[@]}")"
pause_verified_node "$FAULT_NODE"

cat > "$SANDBOX_DIR/gossip-direct-retry.vx" <<'VX'
space create GossipDirectRetrySpace { name = "Gossip Direct Retry"; visibility = "public"; }
VX
GOSSIP_RETRY_RESULT="$SANDBOX_DIR/gossip-direct-retry.json"
if ! HOME="$CLI_HOME" "$VN_BIN" program submit "$SANDBOX_DIR/gossip-direct-retry.vx" > "$GOSSIP_RETRY_RESULT"; then
  resume_verified_node "$FAULT_NODE"
  echo "Direct gossip retry acceptance operation failed." >&2
  cat "$GOSSIP_RETRY_RESULT" >&2 || true
  exit 1
fi
python3 - "$GOSSIP_RETRY_RESULT" <<'PY'
import json, sys
with open(sys.argv[1], encoding="utf-8") as source:
    submission = json.load(source)
assert submission.get("status") == "COMMITTED", "three-live-signer retry scenario did not commit: " + repr(submission)
assert submission.get("consensus_certificate"), "retry scenario commit is missing its quorum certificate"
print("Retry scenario operation committed with a three-of-four quorum.")
PY

RETRY_OBSERVED=0
for _ in $(seq 1 60); do
  RETRIES_AFTER="$(gossip_metric_total evechain_gossip_messages_retried "${ACTIVE_NODES[@]}")"
  if [[ "$RETRIES_AFTER" -gt "$RETRIES_BEFORE" ]]; then
    RETRY_OBSERVED=1
    break
  fi
  sleep 0.5
done
if [[ "$RETRY_OBSERVED" -ne 1 ]]; then
  resume_verified_node "$FAULT_NODE"
  echo "No direct gossip retry was observed while node $FAULT_NODE was paused." >&2
  for i in "${ACTIVE_NODES[@]}"; do
    echo "----- node $i retry metrics -----" >&2
    curl -fsS "http://127.0.0.1:$((18080+i))/metrics" >&2 || true
  done
  exit 1
fi
echo "Observed direct gossip retry: count increased from $RETRIES_BEFORE to $RETRIES_AFTER."
resume_verified_node "$FAULT_NODE"

python3 - <<'PY'
import json, time, urllib.request

last = {}
for attempt in range(120):
    statuses = {}
    for i in range(1, 5):
        statuses[i] = json.loads(
            urllib.request.urlopen(f"http://127.0.0.1:{18080+i}/v1/network/status", timeout=5).read().decode()
        )
    heights = {i: statuses[i]["height"] for i in range(1, 5)}
    roots = {i: statuses[i]["state_root"] for i in range(1, 5)}
    last = {"heights": heights, "roots": roots}
    if len(set(heights.values())) == 1 and len(set(roots.values())) == 1:
        break
    time.sleep(0.25)
else:
    raise SystemExit(f"Paused peer did not catch up after direct gossip retry: {last!r}")
for i in range(1, 5):
    proofs = json.loads(
        urllib.request.urlopen(f"http://127.0.0.1:{18080+i}/v1/ledger/proofs", timeout=5).read().decode()
    )
    assert proofs["chain_valid"] is True, f"node {i} has invalid proofs after gossip retry"
print("Resumed peer caught up; all four nodes again have identical height and state root.")
PY
sleep 1
DEAD_LETTERS_AFTER="$(gossip_metric_total evechain_gossip_messages_dead_lettered "${ACTIVE_NODES[@]}")"
if [[ "$DEAD_LETTERS_AFTER" -gt "$DEAD_LETTERS_BEFORE" ]]; then
  echo "Unexpected direct gossip dead-letter increase during successful retry recovery: $DEAD_LETTERS_BEFORE -> $DEAD_LETTERS_AFTER" >&2
  exit 1
fi
echo "No direct gossip dead-letter increase during the successful retry scenario."

echo "Checking node logs for secret/passphrase leakage..."
for i in 1 2 3 4; do
  if grep -Fq "$EVECHAIN_KEY_PASSPHRASE" "$SANDBOX_DIR/node$i/node.log" 2>/dev/null; then
    echo "ERROR: Passphrase leaked in node $i log!" >&2
    exit 1
  fi
  if grep -qE 'private_key_hex.*[0-9a-f]{64}' "$SANDBOX_DIR/node$i/node.log" 2>/dev/null; then
    echo "ERROR: Private key hex leaked in node $i log!" >&2
    exit 1
  fi
done

echo "=================================================================="
echo "ALL ACCEPTANCE CHECKS PASSED CLEANLY!"
echo "=================================================================="
