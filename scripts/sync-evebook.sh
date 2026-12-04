#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
UPSTREAM_REPO="https://github.com/Evechain/evebook.git"
PINNED_COMMIT="1a080053679625c7979416ccecc6f1003c4b2262"

MODE="check"
TARGET_REF="$PINNED_COMMIT"

for arg in "$@"; do
  case "$arg" in
    --check)
      MODE="check"
      ;;
    --fetch)
      MODE="fetch"
      ;;
    -h|--help)
      echo "Usage: $0 [--check | <ref> --fetch]"
      exit 0
      ;;
    *)
      TARGET_REF="$arg"
      ;;
  esac
done

if [[ "${FETCH_UPSTREAM:-0}" == "1" ]]; then
  MODE="fetch"
fi

echo "Evebook vendor directory: $ROOT/vendor/evebook"
echo "Upstream repository: $UPSTREAM_REPO"
echo "Pinned commit: $PINNED_COMMIT"
echo "Requested target ref: $TARGET_REF"

if [[ ! -d "$ROOT/vendor/evebook/src" || ! -f "$ROOT/vendor/evebook/Cargo.toml" ]]; then
  echo "ERROR: vendored Evebook directory missing or incomplete at $ROOT/vendor/evebook" >&2
  exit 1
fi

python3 - "$ROOT" <<'PY'
import hashlib, pathlib, re, sys, tomllib

root = pathlib.Path(sys.argv[1])
root_cargo = tomllib.loads((root / "Cargo.toml").read_text(encoding="utf-8"))
workspace = root_cargo.get("workspace", {})
members = workspace.get("members", [])
excluded = workspace.get("exclude", [])
if "vendor/evebook" not in members and "vendor/evebook" not in excluded:
    raise SystemExit(
        "ERROR: vendor/evebook must be a workspace member or explicitly excluded "
        "to preserve its pinned source from workspace-wide formatting"
    )

vendor_cargo = tomllib.loads((root / "vendor" / "evebook" / "Cargo.toml").read_text(encoding="utf-8"))
vendor_version = vendor_cargo["package"]["version"]
expected_lang_version = f"evebook/{vendor_version}"

sdk_checks = [
    root / "sdks" / "javascript" / "crypto.js",
    root / "sdks" / "javascript" / "browser.js",
    root / "sdks" / "typescript" / "src" / "crypto.ts",
    root / "sdks" / "typescript" / "src" / "browser.ts",
    root / "sdks" / "python" / "evechain_sdk" / "crypto.py",
    root / "sdks" / "go" / "crypto.go",
]
for path in sdk_checks:
    txt = path.read_text(encoding="utf-8")
    if expected_lang_version not in txt:
        raise SystemExit(f"ERROR: {path} does not match expected language version {expected_lang_version}")

# Verify the complete vendored snapshot, not just the version string. Git blob
# object IDs are SHA-1 over "blob <length>\0<content>", matching GitHub's tree API.
vendor_root = root / "vendor" / "evebook"
manifest_path = vendor_root / "SOURCE_MANIFEST.sha1"
if not manifest_path.is_file():
    raise SystemExit("ERROR: missing vendor/evebook/SOURCE_MANIFEST.sha1")
expected = {}
for line in manifest_path.read_text(encoding="utf-8").splitlines():
    if not line.strip():
        continue
    digest, rel = line.split("  ", 1)
    expected[rel] = digest
actual_paths = {
    path.relative_to(vendor_root).as_posix()
    for path in vendor_root.rglob("*")
    if path.is_file() and path != manifest_path
}
if actual_paths != set(expected):
    missing = sorted(set(expected) - actual_paths)
    unexpected = sorted(actual_paths - set(expected))
    raise SystemExit(f"ERROR: vendored file set differs from manifest; missing={missing}, unexpected={unexpected}")
for rel, expected_sha in expected.items():
    data = (vendor_root / rel).read_bytes()
    actual_sha = hashlib.sha1(f"blob {len(data)}\0".encode("ascii") + data).hexdigest()
    if actual_sha != expected_sha:
        raise SystemExit(f"ERROR: vendored source drift at {rel}: expected {expected_sha}, got {actual_sha}")

adapter_txt = (root / "crates" / "evechain-core" / "src" / "language" / "adapter.rs").read_text(encoding="utf-8")
if "evebook_language" not in adapter_txt:
    raise SystemExit("ERROR: evechain-core language adapter does not reference evebook_language")

print(f"Offline Evebook parity verified (version={vendor_version}, lang={expected_lang_version}).")
PY

if [[ "$MODE" == "fetch" ]]; then
  TMP_DIR="$(mktemp -d)"
  trap 'rm -rf "$TMP_DIR"' EXIT
  git clone --depth 1 "$UPSTREAM_REPO" "$TMP_DIR/evebook"
  if [[ "$TARGET_REF" != "HEAD" ]]; then
    git -C "$TMP_DIR/evebook" fetch --depth 1 origin "$TARGET_REF"
    git -C "$TMP_DIR/evebook" checkout "$TARGET_REF"
  fi
  echo "Upstream HEAD: $(git -C "$TMP_DIR/evebook" rev-parse HEAD)"
  diff -ruN --exclude=target --exclude=.git "$TMP_DIR/evebook" "$ROOT/vendor/evebook"
fi
