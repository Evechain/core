#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
TMP_BASE="$(mktemp -d "${TMPDIR:-/tmp}/vnetwork-script-safety-XXXXXX")"
SLEEPER_PID=""

cleanup() {
  if [[ -n "$SLEEPER_PID" ]] && kill -0 "$SLEEPER_PID" 2>/dev/null; then
    kill "$SLEEPER_PID" 2>/dev/null || true
    wait "$SLEEPER_PID" 2>/dev/null || true
  fi
  rm -rf -- "$TMP_BASE"
}
trap cleanup EXIT

echo "[1/4] Verifying sandbox-down.sh rejects missing ownership marker..."
UNOWNED="$TMP_BASE/unowned"
mkdir -p "$UNOWNED/node1"
touch "$UNOWNED/important-user-file.txt"
if SANDBOX_DIR="$UNOWNED" bash "$ROOT/scripts/sandbox-down.sh" 2>/dev/null; then
  echo "ERROR: sandbox-down.sh should reject directory without ownership marker" >&2
  exit 1
fi
[[ -f "$UNOWNED/important-user-file.txt" ]]

echo "[2/4] Verifying sandbox-down.sh refuses symlinked SANDBOX_DIR and .. traversal..."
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

echo "[3/4] Verifying sandbox-down.sh never kills reused/unrelated PID..."
sleep 30 &
SLEEPER_PID=$!
OWNED="$TMP_BASE/owned_sandbox"
mkdir -p "$OWNED/node1"
echo "owner=vnetwork-sandbox" > "$OWNED/.vnetwork-sandbox-owner"
echo "$SLEEPER_PID" > "$OWNED/node1/node.pid"
cat > "$OWNED/node1/node.meta" <<EOF
pid=${SLEEPER_PID}
binary=/nonexistent/vnetwork-node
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

echo "[4/4] Verifying sandbox-up.sh rejects symlink/dangerous/unmanaged dirs before build..."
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

echo "[5/6] Verifying vendored vectorspace compiler drift check..."
bash "$ROOT/scripts/sync-vectorspace.sh" --check

echo "[6/6] Verifying CI workflows have zero '|| true' bypasses and .env.example declares auth vars..."
if grep -rnE '\|\|\s*true' "$ROOT/.github/workflows"; then
  echo "ERROR: found '|| true' bypass in GitHub Actions workflows" >&2
  exit 1
fi
grep -q "ATLAS_ADMIN_TOKEN" "$ROOT/.env.example"
grep -q "NETWORK_ADMIN_TOKEN" "$ROOT/.env.example"

echo "Shell script safety verification PASSED."

