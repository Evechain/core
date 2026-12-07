"""Authenticated NetworkManifest v2 discovery for the official Python SDK.

Manifest URLs are discovery locators, never trust roots. The caller must pin
the network genesis, signer set, manifest sequence and allowed RPC hostnames.
"""
from __future__ import annotations

import copy
import ipaddress
import json
import time
import urllib.error
import urllib.parse
import urllib.request
from dataclasses import dataclass, field
from typing import Any, Dict, List, Optional, Sequence, Tuple

from .blake3 import blake3_hex
from .canonical import canonical_json_bytes
from .crypto import PROTOCOL_VERSION, verify_ed25519

MANIFEST_DOMAIN = "evechain/network-manifest/v2"


class DiscoveryError(RuntimeError):
    """Raised when a manifest or provider cannot be independently verified."""


@dataclass(frozen=True)
class NetworkDiscoveryOptions:
    profile: str
    network_id: str
    genesis_commitment: str
    signer_epoch: int
    signer_set_hash: str
    quorum_threshold_bps: int
    manifest_sequence: int
    trusted_signers: Sequence[Dict[str, Any]]
    manifest_urls: Sequence[str]
    allowed_rpc_hosts: Sequence[str]
    protocol_version: str = PROTOCOL_VERSION
    previous_manifest_hash: str = ""


@dataclass(frozen=True)
class VerifiedRPCProvider:
    url: str
    operator_id: str
    node_id: str
    peer_id: str
    height: int
    state_root: str


class _NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        return None


def _open_json(url: str, timeout: float = 8.0) -> Dict[str, Any]:
    request = urllib.request.Request(
        url,
        headers={"Accept": "application/json", "Cache-Control": "no-store"},
        method="GET",
    )
    opener = urllib.request.build_opener(_NoRedirect())
    try:
        with opener.open(request, timeout=timeout) as response:
            if not 200 <= response.status < 300:
                raise DiscoveryError(f"GET {url} returned HTTP {response.status}")
            raw = response.read(2 * 1024 * 1024 + 1)
    except urllib.error.HTTPError as exc:
        raise DiscoveryError(f"GET {url} returned HTTP {exc.code}") from exc
    if len(raw) > 2 * 1024 * 1024:
        raise DiscoveryError("network manifest/provider response exceeds 2 MiB")
    value = json.loads(raw.decode("utf-8"))
    if not isinstance(value, dict):
        raise DiscoveryError("network discovery endpoint did not return a JSON object")
    return value


def _validate_https_url(value: str, allowed_hosts: Optional[set[str]] = None) -> urllib.parse.ParseResult:
    try:
        parsed = urllib.parse.urlparse(value)
        host = (parsed.hostname or "").rstrip(".").lower()
        if (
            parsed.scheme != "https"
            or not host
            or parsed.username is not None
            or parsed.password is not None
            or parsed.query
            or parsed.fragment
        ):
            raise DiscoveryError("discovery URLs must use HTTPS and contain no credentials, query or fragment")
        try:
            ip = ipaddress.ip_address(host)
            if not ip.is_global:
                raise DiscoveryError("private, loopback, link-local or reserved IP endpoints are forbidden")
        except ValueError:
            if host == "localhost" or host.endswith((".localhost", ".local", ".internal")):
                raise DiscoveryError("local hostnames are forbidden")
            if allowed_hosts is not None and host not in allowed_hosts:
                raise DiscoveryError(f"RPC hostname {host!r} is not in the trusted allow-list")
        return parsed
    except ValueError as exc:
        raise DiscoveryError("invalid discovery URL") from exc


def _manifest_signing_bytes(manifest: Dict[str, Any]) -> bytes:
    unsigned = copy.deepcopy(manifest)
    unsigned["signatures"] = []
    return canonical_json_bytes({"domain": MANIFEST_DOMAIN, "manifest": unsigned})


def _verify_manifest(manifest: Dict[str, Any], options: NetworkDiscoveryOptions) -> str:
    if (
        manifest.get("manifest_version") != 2
        or str(manifest.get("profile", "")).upper() != options.profile.upper()
        or manifest.get("network_id") != options.network_id
        or str(manifest.get("genesis_commitment", "")).lower() != options.genesis_commitment.lower()
        or manifest.get("protocol_version") != options.protocol_version
        or manifest.get("signer_epoch") != options.signer_epoch
        or manifest.get("signer_set_hash", "").lower() != options.signer_set_hash.lower()
        or manifest.get("quorum_threshold_bps") != options.quorum_threshold_bps
        or manifest.get("sequence") != options.manifest_sequence
    ):
        raise DiscoveryError("manifest does not match the independently pinned network identity")
    quorum = options.quorum_threshold_bps
    if type(quorum) is not int or not 6667 <= quorum <= 10000:
        raise DiscoveryError("trusted genesis quorum threshold is outside the protocol range")
    now_ms = int(time.time() * 1000)
    issued = manifest.get("issued_at_ms")
    expires = manifest.get("expires_at_ms")
    if (
        type(issued) is not int
        or type(expires) is not int
        or issued > now_ms
        or expires <= now_ms
        or expires <= issued
        or expires - issued > 31 * 24 * 60 * 60 * 1000
    ):
        raise DiscoveryError("manifest has expired or contains an invalid validity window")
    previous = manifest.get("previous_manifest_hash")
    if options.manifest_sequence == 1:
        if previous not in (None, ""):
            raise DiscoveryError("initial manifest must not have a predecessor")
    elif not options.previous_manifest_hash or str(previous).lower() != options.previous_manifest_hash.lower():
        raise DiscoveryError("manifest predecessor is not independently pinned")

    signers = sorted((dict(item) for item in options.trusted_signers), key=lambda item: item.get("signer_id", ""))
    if len(signers) < 4:
        raise DiscoveryError("trusted genesis signer set must contain at least four signers")
    if blake3_hex(canonical_json_bytes(signers)).lower() != manifest["signer_set_hash"].lower():
        raise DiscoveryError("trusted signer records do not match the manifest signer-set hash")

    active: Dict[str, Dict[str, Any]] = {}
    node_ids: set[str] = set()
    pubkeys: set[str] = set()
    total_weight = 0
    for signer in signers:
        sid = signer.get("signer_id")
        node_id = signer.get("node_id")
        pubkey = str(signer.get("signer_pubkey_hex", "")).lower()
        weight = signer.get("weight")
        if not sid or not node_id or not isinstance(weight, int) or weight < 0:
            raise DiscoveryError("trusted signer set contains an invalid record")
        if signer.get("active") is True:
            if weight == 0 or sid in active or node_id in node_ids or pubkey in pubkeys:
                raise DiscoveryError("trusted active signer set contains duplicates or zero-weight signers")
            if len(pubkey) != 64:
                raise DiscoveryError("trusted signer contains an invalid Ed25519 public key")
            active[sid] = signer
            node_ids.add(node_id)
            pubkeys.add(pubkey)
            total_weight += weight
    if len(active) < 4 or total_weight <= 0:
        raise DiscoveryError("trusted active signer set is incomplete")

    payload = _manifest_signing_bytes(manifest)
    signatures = manifest.get("signatures")
    if not isinstance(signatures, list):
        raise DiscoveryError("manifest signatures must be an array")
    signed_weight = 0
    seen: set[str] = set()
    for item in signatures:
        if not isinstance(item, dict):
            raise DiscoveryError("malformed manifest signature record")
        sid = item.get("signer_id")
        signer = active.get(sid)
        if signer is None or sid in seen:
            raise DiscoveryError("manifest contains an unknown or duplicate signer")
        if not verify_ed25519(signer["signer_pubkey_hex"], payload, item.get("signature", "")):
            raise DiscoveryError(f"invalid manifest signature from {sid}")
        signed_weight += signer["weight"]
        seen.add(sid)
    if signed_weight * 10000 < total_weight * quorum:
        raise DiscoveryError("manifest signatures do not satisfy the genesis quorum")

    providers = manifest.get("rpc_endpoints")
    seeds = manifest.get("bootstrap_peers")
    if not isinstance(providers, list) or len(providers) < 2 or not isinstance(seeds, list) or len(seeds) < 2:
        raise DiscoveryError("manifest requires at least two approved RPC providers and two bootstrap peers")
    allow = {host.rstrip(".").lower() for host in options.allowed_rpc_hosts}
    seen_urls: set[str] = set()
    seen_nodes: set[str] = set()
    seen_peers: set[str] = set()
    seen_operators: set[str] = set()
    for provider in providers:
        if not isinstance(provider, dict):
            raise DiscoveryError("malformed manifest RPC provider")
        parsed = _validate_https_url(str(provider.get("url", "")), allow)
        if parsed.path not in ("", "/"):
            raise DiscoveryError("RPC provider URL must be an HTTPS origin")
        host = (parsed.hostname or "").rstrip(".").lower()
        if host not in allow:
            raise DiscoveryError("RPC provider host must be explicitly allow-listed")
        normalized = parsed.geturl().rstrip("/").lower()
        operator, node, peer = provider.get("operator_id"), provider.get("node_id"), provider.get("peer_id")
        if not all(isinstance(v, str) and v for v in (operator, node, peer)):
            raise DiscoveryError("RPC provider is missing its operator, node or peer identity")
        if normalized in seen_urls or operator in seen_operators or node in seen_nodes or peer in seen_peers:
            raise DiscoveryError("RPC URLs, operator IDs, node IDs and peer IDs must all be unique")
        seen_urls.add(normalized)
        seen_operators.add(operator)
        seen_nodes.add(node)
        seen_peers.add(peer)
    if len(set(seeds)) != len(seeds) or any(not isinstance(seed, str) or not seed.startswith("/") or any(c in seed for c in "\r\n\0") for seed in seeds):
        raise DiscoveryError("bootstrap peer list contains an invalid or duplicate multiaddress")
    return blake3_hex(canonical_json_bytes(manifest))


def discover_network(options: NetworkDiscoveryOptions) -> Dict[str, Any]:
    """Resolve one pinned network identity to two or more verified live providers."""
    if not options.manifest_urls:
        raise DiscoveryError("at least one manifest mirror URL is required")
    manifests: List[Tuple[Dict[str, Any], str]] = []
    errors: List[str] = []
    for mirror in options.manifest_urls:
        try:
            _validate_https_url(mirror)
            manifest = _open_json(mirror)
            digest = _verify_manifest(manifest, options)
            manifests.append((manifest, digest))
        except Exception as exc:
            errors.append(f"{mirror}: {exc}")
    if not manifests:
        raise DiscoveryError("no manifest mirror returned a valid manifest: " + "; ".join(errors))
    if len({digest for _, digest in manifests}) != 1:
        raise DiscoveryError("manifest mirrors returned conflicting signed documents for the pinned sequence")
    manifest, digest = manifests[0]

    providers: List[VerifiedRPCProvider] = []
    roots: Dict[int, str] = {}
    for descriptor in manifest["rpc_endpoints"]:
        base = str(descriptor["url"]).rstrip("/")
        try:
            _validate_https_url(base, {h.rstrip(".").lower() for h in options.allowed_rpc_hosts})
            info = _open_json(base + "/v1/network/info")
            status = _open_json(base + "/v1/network/status")
            consensus = _open_json(base + "/v1/consensus/status")
            for record in (info, status, consensus):
                if (
                    str(record.get("profile", "")).upper() != options.profile.upper()
                    or record.get("network_id") != options.network_id
                    or str(record.get("genesis_commitment", "")).lower() != options.genesis_commitment.lower()
                    or record.get("protocol_version") != options.protocol_version
                ):
                    raise DiscoveryError("provider reported a foreign network identity")
            if info.get("node_id") != descriptor["node_id"] or info.get("peer_id") != descriptor["peer_id"]:
                raise DiscoveryError("provider node/peer identity differs from signed manifest")
            if info.get("quorum_threshold_bps") != options.quorum_threshold_bps:
                raise DiscoveryError("provider quorum threshold differs from genesis")
            if consensus.get("epoch") != options.signer_epoch or str(consensus.get("signer_set_hash", "")).lower() != options.signer_set_hash.lower():
                raise DiscoveryError("provider signer epoch or set hash differs from trust anchor")
            height = status.get("height")
            root = str(status.get("state_root", "")).lower()
            if type(height) is not int or height < 0 or len(root) != 64:
                raise DiscoveryError("provider returned an invalid height or state root")
            if height in roots and roots[height] != root:
                raise DiscoveryError(f"providers disagree on state root at height {height}")
            roots[height] = root
            providers.append(VerifiedRPCProvider(
                url=base,
                operator_id=descriptor["operator_id"],
                node_id=descriptor["node_id"],
                peer_id=descriptor["peer_id"],
                height=height,
                state_root=root,
            ))
        except Exception as exc:
            errors.append(f"{base}: {exc}")
    if len(providers) < 2:
        raise DiscoveryError("fewer than two manifest-approved RPC providers passed live verification: " + "; ".join(errors))
    providers.sort(key=lambda provider: provider.height, reverse=True)
    return {
        "network_id": options.network_id,
        "profile": options.profile.upper(),
        "manifest": manifest,
        "manifest_hash": digest,
        "base_url": providers[0].url,
        "providers": providers,
    }
