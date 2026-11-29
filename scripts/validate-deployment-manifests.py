#!/usr/bin/env python3
"""Validate Vector Network Compose/Kubernetes deployment manifests without a cluster."""
from __future__ import annotations

import pathlib
import sys
import tomllib

try:
    import yaml
except ImportError as exc:
    raise SystemExit("PyYAML is required: python3 -m pip install PyYAML") from exc

ROOT = pathlib.Path(__file__).resolve().parents[1]
DEPLOY = ROOT / "deploy"
K8S = DEPLOY / "kubernetes"


def fail(message: str) -> None:
    raise SystemExit(f"deployment manifest validation failed: {message}")


def load_yaml(path: pathlib.Path):
    try:
        return list(yaml.safe_load_all(path.read_text(encoding="utf-8")))
    except Exception as exc:
        fail(f"could not parse {path.relative_to(ROOT)}: {exc}")


def require(condition: bool, message: str) -> None:
    if not condition:
        fail(message)


beta = load_yaml(DEPLOY / "docker-compose.beta.yml")[0]
live = load_yaml(DEPLOY / "docker-compose.public.yml")[0]
beta_services = beta.get("services", {})
prod_services = live.get("services", {})

require(all(f"node-{i}" in beta_services for i in range(1, 5)),
        "beta Compose must define four signer nodes")
for i in range(1, 5):
    svc = beta_services[f"node-{i}"]
    env = svc.get("environment", {})
    volumes = svc.get("volumes", [])
    require(env.get("NETWORK_GENESIS_FILE") == "/etc/vnetwork/genesis.json",
            f"beta node-{i} must load the shared genesis")
    require(env.get("NETWORK_ENABLE_VALIDATOR") == "true",
            f"beta node-{i} must be a signer")
    require(svc.get("read_only") is True and "ALL" in svc.get("cap_drop", []),
            f"beta node-{i} must use a read-only root filesystem and drop Linux capabilities")
    require("no-new-privileges:true" in svc.get("security_opt", []),
            f"beta node-{i} must disable privilege escalation")
    require(any(f"./beta/signer-{i}/node-identity.json:" in v for v in volumes),
            f"beta node-{i} must mount its unique node identity")
    require(any(f"./beta/signer-{i}/signer-key.json:" in v for v in volumes),
            f"beta node-{i} must mount its unique signer key")
    require(any(f"./beta/signer-{i}/key-passphrase:" in v for v in volumes),
            f"beta node-{i} must mount its passphrase file read-only")
    require(any("./beta/genesis.json:" in v for v in volumes),
            f"beta node-{i} must mount the shared genesis")

require(all(f"node-{i}" in prod_services for i in range(1, 5)),
        "live Compose must define four signers")
require("bootstrap-seed" in prod_services and "caddy" in prod_services,
        "live Compose requires a bootstrap seed and TLS reverse proxy")
require(set(prod_services["caddy"].get("ports", [])) == {"80:80", "443:443"},
        "live RPC gateway should expose only HTTP redirect/TLS ports")
for i in range(1, 5):
    svc = prod_services[f"node-{i}"]
    env = svc.get("environment", {})
    volumes = svc.get("volumes", [])
    require(env.get("NETWORK_PROFILE") == "LIVE",
            f"live node-{i} must use the LIVE profile")
    require(svc.get("read_only") is True and "ALL" in svc.get("cap_drop", []),
            f"live node-{i} must use a read-only root filesystem and drop Linux capabilities")
    require("no-new-privileges:true" in svc.get("security_opt", []),
            f"live node-{i} must disable privilege escalation")
    require(env.get("NETWORK_GENESIS_FILE") == "/etc/vnetwork/genesis.json",
            f"live node-{i} must load the shared genesis")
    require(env.get("NETWORK_TLS_CONFIGURATION") and "terminated_by_reverse_proxy" in env["NETWORK_TLS_CONFIGURATION"],
            f"live node-{i} must trust only the explicitly configured TLS proxy")
    require(not any("8080:" in p for p in svc.get("ports", [])),
            f"live signer-{i} API port must not be published directly")
    require(any(f"./live/signer-{i}/signer-key.json:" in v for v in volumes),
            f"live node-{i} must mount a unique signer key")

# Parse every Kubernetes YAML and validate the base and live Kustomize references.
for path in sorted(K8S.rglob("*.yaml")):
    load_yaml(path)

def load_kustomization(path: pathlib.Path):
    docs = load_yaml(path)
    require(len(docs) == 1 and docs[0].get("kind") == "Kustomization",
            f"{path.relative_to(ROOT)} is not a Kustomization")
    obj = docs[0]
    for entry in obj.get("resources", []):
        require((path.parent / entry).exists(),
                f"{path.relative_to(ROOT)} references missing resource {entry}")
    for patch in obj.get("patches", []):
        if "path" in patch:
            require((path.parent / patch["path"]).is_file(),
                    f"{path.relative_to(ROOT)} references missing patch {patch['path']}")

base_k = load_kustomization(K8S / "kustomization.yaml")
prod_k = load_kustomization(K8S / "live" / "kustomization.yaml")

docs = {
    (doc.get("kind"), doc.get("metadata", {}).get("name")): doc
    for doc in load_yaml(K8S / "bootstrap-statefulset.yaml")
    + load_yaml(K8S / "signer-statefulset.yaml")
    + load_yaml(K8S / "api-service.yaml")
    + load_yaml(K8S / "bootstrap-pdb.yaml")
    + load_yaml(K8S / "signer-pdb.yaml")
}
bootstrap = docs[("StatefulSet", "vnetwork-bootstrap")]
signers = docs[("StatefulSet", "vnetwork-signer")]
require(bootstrap["spec"]["replicas"] == 2, "Kubernetes base should provision two bootstrap seeds")
require(signers["spec"]["replicas"] == 4, "Kubernetes base should provision four signers")
base_bootstrap_pdb = docs[("PodDisruptionBudget", "vnetwork-bootstrap-pdb")]
base_signer_pdb = docs[("PodDisruptionBudget", "vnetwork-signer-pdb")]
require(base_bootstrap_pdb["spec"].get("minAvailable") == 1,
        "Kubernetes base must keep at least one bootstrap seed available during voluntary disruptions")
require(base_signer_pdb["spec"].get("minAvailable") == 3,
        "Kubernetes base must keep at least three signers available during voluntary disruptions")
expected_version = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))["package"]["version"]
for workload in (bootstrap, signers):
    pod_spec = workload["spec"]["template"]["spec"]
    require(any(secret.get("name") == "ghcr-pull" for secret in pod_spec.get("imagePullSecrets", [])),
            f"{workload['metadata']['name']} must reference the GHCR read-only pull secret")
    image = pod_spec["containers"][0].get("image", "")
    require(image == f"ghcr.io/vnetworkx/vnetwork-node:{expected_version}",
            f"{workload['metadata']['name']} image tag must match Cargo release {expected_version}")

for workload, secret_name, required_files in [
    (bootstrap, "vnetwork-bootstrap-identities", ["node-identity.json", "passphrase"]),
    (signers, "vnetwork-signer-identities", ["node-identity.json", "signer-key.json", "passphrase"]),
]:
    template = workload["spec"]["template"]["spec"]
    mounts = template["containers"][0]["volumeMounts"]
    pod_security = template.get("securityContext", {})
    require(pod_security.get("runAsNonRoot") is True and pod_security.get("runAsUser") == 10001,
            f"{workload['metadata']['name']} must run as its dedicated non-root UID")
    require(pod_security.get("runAsGroup") == 10001 and pod_security.get("fsGroup") == 10001,
            f"{workload['metadata']['name']} must grant the node group access to mounted keys and data")
    require(template["containers"][0].get("securityContext", {}).get("readOnlyRootFilesystem") is True,
            f"{workload['metadata']['name']} must use a read-only container root filesystem")
    require(any(m.get("name") == "tmp" and m.get("mountPath") == "/tmp" for m in mounts),
            f"{workload['metadata']['name']} must mount its bounded writable temporary directory")
    volumes = template.get("volumes", [])
    secret_volumes = [
        volume for volume in volumes
        if volume.get("secret", {}).get("secretName") == secret_name
    ]
    require(len(secret_volumes) == 1,
            f"{workload['metadata']['name']} must define exactly one volume backed by Secret {secret_name}")
    secret_volume_name = secret_volumes[0].get("name")
    require(bool(secret_volume_name),
            f"{workload['metadata']['name']} Secret volume {secret_name} must have a volume name")
    require(any(v.get("emptyDir", {}).get("medium") == "Memory" and v.get("name") == "key-material" for v in volumes),
            f"{workload['metadata']['name']} must stage key material in a memory-backed volume")
    require(any(v.get("configMap", {}).get("name") == "vnetwork-genesis" for v in volumes),
            f"{workload['metadata']['name']} must mount the shared vnetwork-genesis ConfigMap")
    require(any(m.get("name") == "data" and m.get("mountPath") == "/var/lib/vnetwork" for m in mounts),
            f"{workload['metadata']['name']} must mount its persistent volume at /var/lib/vnetwork")
    require(any(m.get("name") == "key-material" and m.get("mountPath") == "/etc/vnetwork/keys" and m.get("readOnly") is True for m in mounts),
            f"{workload['metadata']['name']} must mount prepared key material read-only")
    claims = workload["spec"].get("volumeClaimTemplates", [])
    require(any(claim.get("metadata", {}).get("name") == "data" for claim in claims),
            f"{workload['metadata']['name']} must declare a data PersistentVolumeClaim template")
    init_containers = template.get("initContainers", [])
    require(len(init_containers) == 1 and init_containers[0].get("name") == "prepare-node-keys",
            f"{workload['metadata']['name']} must prepare private key files before node startup")
    init = init_containers[0]
    init_security = init.get("securityContext", {})
    require(init_security.get("runAsNonRoot") is True and init_security.get("runAsUser") == 10001
            and init_security.get("runAsGroup") == 10001,
            f"{workload['metadata']['name']} key preparation init container must run as the node's non-root identity")
    require("CHOWN" not in init_security.get("capabilities", {}).get("add", [])
            and "ALL" in init_security.get("capabilities", {}).get("drop", []),
            f"{workload['metadata']['name']} key preparation init container must not need elevated capabilities")
    init_mounts = init.get("volumeMounts", [])
    require(any(
        mount.get("name") == secret_volume_name
        and mount.get("mountPath") == "/source"
        and mount.get("readOnly") is True
        for mount in init_mounts
    ), f"{workload['metadata']['name']} init container must read the pod's Secret volume read-only")
    require(any(m.get("name") == "key-material" and m.get("mountPath") == "/key-material" for m in init_mounts),
            f"{workload['metadata']['name']} init container must write to the private key-material volume")
    args = "\\n".join(init.get("args", []))
    require("umask 077" in args and "chmod 0600" in args and "chown " not in args,
            f"{workload['metadata']['name']} init container must create owner-only key files without privilege escalation")
    for required in required_files:
        require(f"${{POD_NAME}}-{required}" in args,
                f"{workload['metadata']['name']} init container must select per-pod {required} by stable pod name")
    node_env = {entry["name"]: entry.get("value") for entry in template["containers"][0].get("env", [])}
    require(node_env.get("NETWORK_KEY_PASSPHRASE_FILE") == "/etc/vnetwork/keys/key-passphrase",
            f"{workload['metadata']['name']} node must read the prepared strict-permission passphrase file")

services = [d for d in docs.values() if d.get("kind") == "Service"]
require(any(s.get("metadata", {}).get("name") == "vnetwork-signer" and s.get("spec", {}).get("clusterIP") == "None" for s in services),
        "Kubernetes signer StatefulSet requires a headless peer-discovery service")
require(any(s.get("metadata", {}).get("name") == "vnetwork-bootstrap" and s.get("spec", {}).get("clusterIP") == "None" for s in services),
        "Kubernetes bootstrap StatefulSet requires a headless peer-discovery service")

live_docs = {
    (doc.get("kind"), doc.get("metadata", {}).get("name")): doc
    for doc in load_yaml(K8S / "live" / "bootstrap-statefulset.yaml")
    + load_yaml(K8S / "live" / "signer-statefulset.yaml")
    + load_yaml(K8S / "live" / "api-service.yaml")
    + load_yaml(K8S / "live" / "ingress.yaml")
    + load_yaml(K8S / "live" / "bootstrap-pdb.yaml")
    + load_yaml(K8S / "live" / "signer-pdb.yaml")
}
live_bootstrap = live_docs[("StatefulSet", "vnetwork-bootstrap")]
live_signers = live_docs[("StatefulSet", "vnetwork-signer")]
live_ingress = live_docs[("Ingress", "vnetwork-api-ingress")]
require(live_bootstrap["spec"]["replicas"] == 2,
        "live Kubernetes must define two bootstrap seeds")
require(live_signers["spec"]["replicas"] == 4,
        "live Kubernetes must define four signer replicas")
for workload in (live_bootstrap, live_signers):
    template = workload["spec"]["template"]["spec"]
    require(any(secret.get("name") == "ghcr-pull" for secret in template.get("imagePullSecrets", [])),
            f"live workload {workload['metadata']['name']} must reference the GHCR read-only pull secret")
    image = template["containers"][0].get("image", "")
    require(image == f"ghcr.io/vnetworkx/vnetwork-node:{expected_version}",
            f"live workload {workload['metadata']['name']} image tag must match Cargo release {expected_version}")
    env = {entry["name"]: entry.get("value") for entry in template["containers"][0].get("env", [])}
    require(env.get("NETWORK_PROFILE") == "LIVE",
            f"live workload {workload['metadata']['name']} must use LIVE profile")
    require(env.get("NETWORK_ID") == "vector-main",
            f"live workload {workload['metadata']['name']} must use the shared live network ID")
    require(env.get("NETWORK_NAME") == "Vector Network Live",
            f"live workload {workload['metadata']['name']} must match live genesis network name")
    require(env.get("NETWORK_GENESIS_FILE") == "/etc/vnetwork/genesis/genesis.json",
            f"live workload {workload['metadata']['name']} must use shared genesis")
    security = template.get("securityContext", {})
    require(security.get("runAsNonRoot") is True and security.get("runAsUser") == 10001,
            f"live workload {workload['metadata']['name']} must use non-root identity")
    require(security.get("fsGroup") == 10001,
            f"live workload {workload['metadata']['name']} must grant group access to key and data volumes")
    require(template["containers"][0].get("securityContext", {}).get("readOnlyRootFilesystem") is True,
            f"live workload {workload['metadata']['name']} must use a read-only root filesystem")
    require(any(m.get("name") == "tmp" and m.get("mountPath") == "/tmp" for m in template["containers"][0]["volumeMounts"]),
            f"live workload {workload['metadata']['name']} must have an explicit temporary mount")
live_bootstrap_pdb = live_docs[("PodDisruptionBudget", "vnetwork-bootstrap-pdb")]
live_signer_pdb = live_docs[("PodDisruptionBudget", "vnetwork-signer-pdb")]
require(live_bootstrap_pdb["spec"].get("minAvailable") == 1,
        "live must keep at least one bootstrap seed available during voluntary disruptions")
require(live_signer_pdb["spec"].get("minAvailable") == 3,
        "live must keep at least three signers available during voluntary disruptions")
for workload, keys in (
    (live_bootstrap, ["kubernetes.io/hostname"]),
    (live_signers, ["topology.kubernetes.io/zone", "kubernetes.io/hostname"]),
):
    constraints = workload["spec"]["template"]["spec"].get("topologySpreadConstraints", [])
    for key in keys:
        require(any(item.get("topologyKey") == key and item.get("whenUnsatisfiable") == "DoNotSchedule"
                    for item in constraints),
                f"live workload {workload['metadata']['name']} must enforce placement spread across {key}")
tls = live_ingress.get("spec", {}).get("tls", [])
rules = live_ingress.get("spec", {}).get("rules", [])
require(bool(tls) and tls[0].get("secretName") == "vnetwork-rpc-tls",
        "live Kubernetes ingress must terminate TLS using vnetwork-rpc-tls")
require(bool(rules) and rules[0].get("host") == "rpc.your-domain.tld",
        "live Kubernetes ingress must include its documented RPC host placeholder")

print("Deployment manifest validation passed (Compose topology, shared genesis, per-node keys, non-root Kubernetes, persistent volumes, TLS ingress and Kustomize references).")
