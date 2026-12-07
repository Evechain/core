#!/usr/bin/env bash
set -Eeuo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
GENESIS=""
MANIFEST=""
FOUNDER_ENDPOINTS=""
SIGNER_ENDPOINTS=""
DURATION=120
INTERVAL=10
NODE_BIN="${EVECHAIN_NODE_BIN:-$ROOT/target/release/evechain-node}"

usage() {
  cat >&2 <<'EOF'
Run Beta founder-exit acceptance after operators manually stop all founder-owned
signer, seed, RPC, DNS and hosting infrastructure.

Usage:
  scripts/accept-beta-founder-exit.sh \
    --genesis-file <canonical-genesis.json> \
    --manifest-file <quorum-signed-manifest.json> \
    --founder-endpoints <founder-https-origins.txt> \
    --independent-signer-endpoints <three-or-more-https-origins.txt> \
    [--duration-seconds 120] [--interval-seconds 10] [--node-bin <evechain-node>]

This tool does not shut down infrastructure. The outage is an operator action.
It verifies the founder endpoints stay unreachable, three or more distinct
signers remain responsive, every approved RPC matches the manifest/genesis,
the independent nodes converge, and the ledger advances during the outage.
EOF
}

while (($#)); do
  case "$1" in
    --genesis-file) GENESIS="${2:?missing genesis}"; shift 2 ;;
    --manifest-file) MANIFEST="${2:?missing manifest}"; shift 2 ;;
    --founder-endpoints) FOUNDER_ENDPOINTS="${2:?missing founder endpoint file}"; shift 2 ;;
    --independent-signer-endpoints) SIGNER_ENDPOINTS="${2:?missing signer endpoint file}"; shift 2 ;;
    --duration-seconds) DURATION="${2:?missing duration}"; shift 2 ;;
    --interval-seconds) INTERVAL="${2:?missing interval}"; shift 2 ;;
    --node-bin) NODE_BIN="${2:?missing node binary}"; shift 2 ;;
    -h|--help) usage; exit 0 ;;
    *) echo "Unknown option: $1" >&2; usage >&2; exit 2 ;;
  esac
done

for file in "$GENESIS" "$MANIFEST" "$FOUNDER_ENDPOINTS" "$SIGNER_ENDPOINTS"; do
  if [[ -z "$file" || ! -f "$file" || -L "$file" ]]; then
    echo "Required regular input file is missing or symlinked: $file" >&2
    exit 2
  fi
done
if ! [[ "$DURATION" =~ ^[0-9]+$ ]] || ((DURATION < 60 || DURATION > 3600)); then
  echo "duration must be 60..3600 seconds" >&2
  exit 2
fi
if ! [[ "$INTERVAL" =~ ^[0-9]+$ ]] || ((INTERVAL < 5 || INTERVAL > 60)); then
  echo "interval must be 5..60 seconds" >&2
  exit 2
fi
if [[ ! -x "$NODE_BIN" ]]; then
  echo "evechain-node executable not found: $NODE_BIN" >&2
  exit 127
fi

"$NODE_BIN" verify-manifest --genesis-file "$GENESIS" --manifest-file "$MANIFEST" >/dev/null

python3 - "$GENESIS" "$MANIFEST" "$FOUNDER_ENDPOINTS" "$SIGNER_ENDPOINTS" "$DURATION" "$INTERVAL" <<'PY'
import json, pathlib, sys, time, urllib.error, urllib.parse, urllib.request

genesis_path, manifest_path, founder_path, signer_path = map(pathlib.Path, sys.argv[1:5])
duration, interval = int(sys.argv[5]), int(sys.argv[6])
genesis = json.loads(genesis_path.read_text(encoding="utf-8"))
manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
if genesis.get("profile") != "BETA" or manifest.get("profile") != "BETA":
    raise SystemExit("founder-exit acceptance is Beta-only")
network_id = genesis.get("network_id")
commitment = manifest.get("genesis_commitment")
signer_hash = manifest.get("signer_set_hash")
quorum = genesis.get("consensus_parameters", {}).get("quorum_threshold_bps")
if not network_id or not commitment or manifest.get("quorum_threshold_bps") != quorum:
    raise SystemExit("genesis and manifest identity/quorum do not match")
active_genesis_signers = {
    signer.get("node_id")
    for signer in genesis.get("initial_signers", [])
    if signer.get("active") is True and int(signer.get("weight", 0)) > 0
}
if len(active_genesis_signers) < 4:
    raise SystemExit("canonical genesis must have at least four active signers")

def read_origins(path):
    values = [line.strip() for line in path.read_text(encoding="utf-8").splitlines()
              if line.strip() and not line.lstrip().startswith("#")]
    for value in values:
        parsed = urllib.parse.urlparse(value)
        if (parsed.scheme != "https" or not parsed.netloc or parsed.path not in ("", "/")
                or parsed.query or parsed.fragment or parsed.username or parsed.password):
            raise SystemExit("endpoint must be an HTTPS origin without credentials/path/query: " + value)
    return list(dict.fromkeys(value.rstrip("/") for value in values))

founder_urls = read_origins(founder_path)
signer_urls = read_origins(signer_path)
providers = manifest.get("rpc_endpoints", [])
provider_urls = [item["url"].rstrip("/") for item in providers]
if not founder_urls:
    raise SystemExit("founder endpoint file must contain at least one origin")
if len(signer_urls) < 3:
    raise SystemExit("at least three independent signer API origins are required")
if len(provider_urls) < 2 or len(set(provider_urls)) != len(provider_urls):
    raise SystemExit("manifest must contain at least two unique RPC providers")

class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        return None
opener = urllib.request.build_opener(NoRedirect)

def get_json(url, timeout=5):
    request = urllib.request.Request(
        url,
        headers={"Accept": "application/json", "Cache-Control": "no-store"},
    )
    with opener.open(request, timeout=timeout) as response:
        if response.status < 200 or response.status >= 300:
            raise RuntimeError("HTTP " + str(response.status))
        return json.loads(response.read().decode("utf-8"))

def require_founder_down():
    reachable = []
    for base in founder_urls:
        try:
            get_json(base + "/healthz", timeout=3)
            reachable.append(base)
        except Exception:
            pass
    if reachable:
        raise RuntimeError("founder-controlled endpoints are still reachable: " + ", ".join(reachable))

def inspect(base, expected_node=None):
    for route in ("/healthz", "/readyz"):
        get_json(base + route)
    info = get_json(base + "/v1/network/info")
    status = get_json(base + "/v1/network/status")
    consensus = get_json(base + "/v1/consensus/status")
    for record in (info, status, consensus):
        if str(record.get("profile", "")).upper() != "BETA" or record.get("network_id") != network_id:
            raise RuntimeError(base + " reported a foreign network identity")
        if str(record.get("genesis_commitment", "")).lower() != str(commitment).lower():
            raise RuntimeError(base + " reported a different genesis commitment")
    if expected_node and (
        info.get("node_id") != expected_node.get("node_id")
        or info.get("peer_id") != expected_node.get("peer_id")
    ):
        raise RuntimeError(base + " node/peer identity does not match signed manifest")
    if str(consensus.get("signer_set_hash", "")).lower() != str(signer_hash).lower():
        raise RuntimeError(base + " signer-set hash differs from canonical genesis")
    if int(info.get("quorum_threshold_bps", -1)) != int(quorum):
        raise RuntimeError(base + " quorum threshold differs from canonical genesis")
    height = int(status.get("height", -1))
    root = str(status.get("state_root", "")).lower()
    if height < 0 or len(root) != 64:
        raise RuntimeError(base + " returned invalid height/state root")
    return {"url": base, "height": height, "state_root": root, "node_id": info.get("node_id")}

def check_signers():
    states = [inspect(url) for url in signer_urls]
    signer_nodes = {item["node_id"] for item in states}
    if len(signer_nodes) != len(states):
        raise RuntimeError("signer API endpoints do not represent distinct nodes")
    if not signer_nodes.issubset(active_genesis_signers):
        raise RuntimeError("signer API endpoints do not map to active signer nodes in canonical genesis")
    heights = {item["height"] for item in states}
    roots = {item["state_root"] for item in states}
    if len(heights) != 1 or len(roots) != 1:
        raise RuntimeError("independent signer nodes have not converged to one height/state root")
    return states[0]["height"], states[0]["state_root"]

def check_providers():
    states = [inspect(item["url"].rstrip("/"), item) for item in providers]
    heights = {item["height"] for item in states}
    roots = {item["state_root"] for item in states}
    if len(heights) != 1 or len(roots) != 1:
        raise RuntimeError("independent RPC providers have not converged to one height/state root")
    return states[0]["height"], states[0]["state_root"]

require_founder_down()
signer_height, signer_root = check_signers()
provider_height, provider_root = check_providers()
if signer_height != provider_height or signer_root != provider_root:
    raise SystemExit("independent signer and RPC groups disagree before outage observation")
baseline = signer_height
deadline = time.monotonic() + duration
observations = []
while time.monotonic() < deadline:
    require_founder_down()
    signer_height, signer_root = check_signers()
    provider_height, provider_root = check_providers()
    if signer_height != provider_height or signer_root != provider_root:
        raise SystemExit("independent signer and RPC groups disagree during founder outage")
    observations.append({
        "height": signer_height,
        "state_root": signer_root,
        "elapsed_seconds": duration - max(0, deadline - time.monotonic()),
    })
    time.sleep(min(interval, max(0, deadline - time.monotonic())))
final_height = observations[-1]["height"] if observations else baseline
if final_height <= baseline:
    raise SystemExit("ledger did not advance during founder outage (baseline=%d final=%d)" % (baseline, final_height))
print(json.dumps({
    "accepted": True,
    "test": "BETA_FOUNDER_EXIT",
    "network_id": network_id,
    "genesis_commitment": commitment,
    "manifest_sequence": manifest.get("sequence"),
    "founder_endpoints_unreachable": founder_urls,
    "independent_signer_api_count": len(signer_urls),
    "independent_rpc_provider_count": len(provider_urls),
    "baseline_height": baseline,
    "final_height": final_height,
    "observations": observations,
    "duration_seconds": duration,
}, indent=2))
PY
