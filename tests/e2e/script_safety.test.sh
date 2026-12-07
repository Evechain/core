#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
TMP_BASE="$(mktemp -d "${TMPDIR:-/tmp}/evechain-script-safety-XXXXXX")"
SLEEPER_PID=""

cleanup() {
  if [[ -n "$SLEEPER_PID" ]] && kill -0 "$SLEEPER_PID" 2>/dev/null; then
    kill "$SLEEPER_PID" 2>/dev/null || true
    wait "$SLEEPER_PID" 2>/dev/null || true
  fi
  rm -rf -- "$TMP_BASE"
}
trap cleanup EXIT

echo "[1/7] Verifying sandbox-down.sh rejects missing ownership marker..."
UNOWNED="$TMP_BASE/unowned"
mkdir -p "$UNOWNED/node1"
touch "$UNOWNED/important-user-file.txt"
if SANDBOX_DIR="$UNOWNED" bash "$ROOT/scripts/sandbox-down.sh" 2>/dev/null; then
  echo "ERROR: sandbox-down.sh should reject directory without ownership marker" >&2
  exit 1
fi
[[ -f "$UNOWNED/important-user-file.txt" ]]

echo "[2/7] Verifying sandbox-down.sh refuses symlinked SANDBOX_DIR and .. traversal..."
REAL_TGT="$TMP_BASE/real_tgt"
mkdir -p "$REAL_TGT"
ln -s "$REAL_TGT" "$TMP_BASE/sym_dir"
if SANDBOX_DIR="$TMP_BASE/sym_dir" bash "$ROOT/scripts/sandbox-down.sh" 2>/dev/null; then
  echo "ERROR: sandbox-down.sh should reject symlink SANDBOX_DIR" >&2
  exit 1
fi
if SANDBOX_DIR="$TMP_BASE/../evil" bash "$ROOT/scripts/sandbox-down.sh" 2>/dev/null; then
  echo "ERROR: sandbox-down.sh should reject '..' path traversal" >&2
  exit 1
fi

echo "[3/7] Verifying sandbox-down.sh never kills reused/unrelated PID..."
sleep 30 &
SLEEPER_PID=$!
OWNED="$TMP_BASE/owned_sandbox"
mkdir -p "$OWNED/node1"
echo "owner=evechain-sandbox" > "$OWNED/.evechain-sandbox-owner"
echo "$SLEEPER_PID" > "$OWNED/node1/node.pid"
cat > "$OWNED/node1/node.meta" <<EOF
pid=${SLEEPER_PID}
binary=/nonexistent/evechain-node
config=${OWNED}/node1/node.toml
EOF

SANDBOX_DIR="$OWNED" bash "$ROOT/scripts/sandbox-down.sh" 2>/dev/null
if ! kill -0 "$SLEEPER_PID" 2>/dev/null; then
  echo "ERROR: sandbox-down.sh signaled unrelated process PID $SLEEPER_PID!" >&2
  exit 1
fi
if [[ -f "$OWNED/node1/node.pid" ]]; then
  echo "ERROR: stale pidfile was not removed after mismatch check" >&2
  exit 1
fi
kill "$SLEEPER_PID" 2>/dev/null || true
wait "$SLEEPER_PID" 2>/dev/null || true
SLEEPER_PID=""

echo "[4/7] Verifying sandbox-up.sh rejects symlink/dangerous/unmanaged dirs before build..."
for bad in "/" "$ROOT" "$TMP_BASE/sym_dir" "$TMP_BASE/.."; do
  if SANDBOX_DIR="$bad" bash "$ROOT/scripts/sandbox-up.sh" 2>/dev/null; then
    echo "ERROR: sandbox-up.sh should have rejected SANDBOX_DIR=$bad" >&2
    exit 1
  fi
done
if SANDBOX_DIR="$UNOWNED" bash "$ROOT/scripts/sandbox-up.sh" 2>/dev/null; then
  echo "ERROR: sandbox-up.sh should reject unmanaged non-empty directory" >&2
  exit 1
fi
[[ -f "$UNOWNED/important-user-file.txt" ]]

echo "[5/7] Verifying sandbox-generated nodes do not request an unsupported relay server..."
if grep -qE '^[[:space:]]*enable_relay_server[[:space:]]*=[[:space:]]*true([[:space:]]*(#.*)?)?$' "$ROOT/scripts/sandbox-up.sh"; then
  echo "ERROR: sandbox-up.sh enables a relay server that this node binary does not implement." >&2
  exit 1
fi
grep -qE '^[[:space:]]*enable_relay_server[[:space:]]*=[[:space:]]*false([[:space:]]*(#.*)?)?$' "$ROOT/scripts/sandbox-up.sh"

if grep -q 'EVECHAIN_EVECHAIN_ID' "$ROOT/scripts/test-network.sh"; then
  echo "ERROR: acceptance tests must use the canonical EVECHAIN_ID variable." >&2
  exit 1
fi
grep -Fq 'network_id = os.environ["EVECHAIN_ID"]' "$ROOT/scripts/test-network.sh"

echo "[6/7] Verifying vendored Evebook language compiler drift check..."
bash "$ROOT/scripts/sync-evebook.sh" --check

echo "[7/7] Verifying CI workflows have zero '|| true' bypasses and .env.example declares auth vars..."
if grep -rnE '\|\|\s*true' "$ROOT/.github/workflows"; then
  echo "ERROR: found '|| true' bypass in GitHub Actions workflows" >&2
  exit 1
fi
grep -q "^EVECHAIN_ADMIN_TOKEN=" "$ROOT/.env.example"

echo "[8/8] Verifying the deprecated deployment generator cannot create shared Beta or Live keys..."
if bash "$ROOT/scripts/prepare-network-deployment.sh" --profile BETA 2>/dev/null; then
  echo "ERROR: deprecated generator unexpectedly succeeded" >&2
  exit 1
fi
if ! bash "$ROOT/scripts/prepare-network-deployment.sh" --help >/dev/null 2>&1; then
  echo "ERROR: deprecated generator help should remain available" >&2
  exit 1
fi
echo "Shell script safety verification PASSED."

