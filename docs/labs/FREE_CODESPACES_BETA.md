# Free iPhone-only Evechain Beta laboratory with GitHub Codespaces

## Purpose and limits

This runbook creates a new, disposable four-node network whose profile is BETA inside one personal GitHub Codespace. It is useful for building Core, exercising the existing Beta Docker Compose topology, verifying embedded node APIs, and testing the Explorer's Beta connection.

It does not join an existing public Evechain Beta network. It creates its own genesis, network ID and four signer identities. The four containers share one Codespace, one Docker daemon and one administrative owner. This is not an independently operated or production network and must not be advertised as the official Beta network.

To join an already established Beta network instead, obtain its existing shared genesis file and independently published commitment, exact network ID, protocol version and real bootstrap multiaddresses. Do not run the genesis-provisioning step against an existing network.

## Free-usage precautions

GitHub's current documentation states that personal Free accounts include 120 Codespaces core-hours and 15 GB-month of storage. A two-core Codespace consumes two core-hours per active hour, so 120 core-hours correspond to up to 60 active hours on that machine type. Free Codespaces usage is included for personal accounts, not organisation accounts. When the included quota is exhausted, GitHub restricts further Codespaces use unless payment details and a spending limit are configured.

Before creating the Codespace:

1. Open https://github.com/settings/billing.
2. Check the remaining Codespaces compute and storage allowance.
3. Use the two-core machine only.
4. Do not add a payment method or enable paid usage.
5. If GitHub warns that the Codespace would be billable or asks for payment details, cancel creation.

GitHub's default idle timeout is 30 minutes. Stop the Codespace when you are not using it. The included-usage rules are documented at https://docs.github.com/en/codespaces/troubleshooting/troubleshooting-included-usage.

## Create the Codespace from the prepared branch

Repository: https://github.com/judeibor/core

Branch: lab/free-codespaces-beta

1. Open the repository in Safari.
2. Switch to branch lab/free-codespaces-beta.
3. Tap Code, then Codespaces.
4. Select Create codespace on lab/free-codespaces-beta.
5. Choose the two-core machine.
6. Confirm that usage is billed to your personal GitHub account's included allowance. Do not accept a paid machine.
7. Wait for the dev container to finish building.

On iPhone, use Safari's Request Desktop Website and rotate to landscape if the editor layout is cramped.

The committed .devcontainer/devcontainer.json installs Docker-in-Docker with Docker Compose v2 and Python 3. It preconfigures port 8088 as private. Docker ports 8080–8083 and P2P ports 9001–9004 are intentionally not forwarded.

## Check the environment

Open Terminal → New Terminal in the Codespace and run:

~~~bash
docker --version
docker compose version
docker info
python3 --version
~~~

All four commands should succeed. If Docker is unavailable, use the Codespaces command palette and choose Codespaces: Rebuild Container, or delete and recreate the Codespace after confirming that .devcontainer/devcontainer.json exists on the branch.

Before launching anything, validate the checked-in scripts:

~~~bash
bash -n scripts/codespaces-beta-up.sh scripts/codespaces-beta-down.sh
python3 -m py_compile scripts/codespaces-readonly-proxy.py
~~~

Both commands should return to the prompt without output or errors.

## Start the disposable four-node Beta lab

From the repository root, run:

~~~bash
bash scripts/codespaces-beta-up.sh
~~~

The script:

- Builds evechain-node and the eve CLI from the checked-out Core source using deploy/Dockerfile.node.
- Creates a temporary zero-drain-fee policy for this lab only.
- Generates a new shared BETA genesis and four encrypted lab signer/node identities, unless a matching lab genesis already exists.
- Starts the four services from deploy/docker-compose.beta.yml using the same prebuilt node image.
- Waits for all four API health checks.
- Verifies that all nodes report the same BETA network ID, protocol version, genesis commitment, height and state root, with connected peers and four active lab signers.
- Starts a GET-only proxy on port 8088.

Generated private keys, passphrases, deploy/beta, .codespaces, and Docker build context exclusions are protected by .gitignore and .dockerignore. Do not remove these protections and do not commit generated lab identities.

The default lab network ID is evechain-beta-codespaces-lab. To use a different ID before the first provisioning run, set EVECHAIN_BETA_LAB_ID. Do not change it after genesis has been created unless you are intentionally creating a separate fresh lab and have handled the old keys and volumes.

## Test the API locally

From the Codespace terminal:

~~~bash
curl -fsS http://127.0.0.1:8088/healthz
curl -fsS http://127.0.0.1:8088/readyz
curl -fsS http://127.0.0.1:8088/v1/network/status
curl -fsS http://127.0.0.1:8088/v1/explorer/network
~~~

The network status must identify the lab network as BETA and the default lab network ID as evechain-beta-codespaces-lab. The four nodes must report one shared genesis commitment and state root. A freshly provisioned network may remain at height zero until it has accepted its first operation.

## Obtain a temporary HTTPS URL

The Codespace automatically detects port 8088.

1. Open the PORTS tab in the Codespaces editor.
2. Confirm that port 8088 is present.
3. Keep ports 8080, 8081, 8082 and 8083 unforwarded. Keep P2P ports 9001–9004 unforwarded.
4. Open the visibility menu for port 8088.
5. Change its visibility from Private to Public only when you are ready to test the API externally.
6. Copy the forwarded address. It normally looks like https://<codespace-name>-8088.app.github.dev, but use the exact URL GitHub displays.

Test the exact forwarded URL by opening:

- /healthz
- /readyz
- /v1/network/status
- /v1/explorer/network

The public port routes only to scripts/codespaces-readonly-proxy.py. It permits GET requests to the local Node 1 API, blocks write methods, blocks administrative/backup/connect routes, and has a fixed loopback upstream. Never forward the node API ports directly.

A public Codespaces URL is temporary and tied to the active Codespace. Anyone who obtains a public URL can read the data exposed by the proxy. It is not suitable for production RPC, and it will stop working when the Codespace stops.

## Connect a Preview Explorer

After the external HTTPS URL works, it may be used only in a non-production Preview deployment for testing. Set the Preview environment variable:

~~~text
EVECHAIN_BETA_API_URL=<the exact public port-8088 URL>
~~~

Do not change the production Worker variables, do not set EVECHAIN_LIVE_API_URL, and do not present the Codespaces lab as the official public Beta network.

This temporary endpoint check is connectivity testing, not proof of independently trusted network identity. The Explorer's signed manifest and multi-provider verification work remains a separate engineering stage.

## Stop and resume

To stop the proxy and all four lab containers while preserving the generated lab identities and Docker volumes:

~~~bash
bash scripts/codespaces-beta-down.sh
~~~

When you return to the same Codespace, run bash scripts/codespaces-beta-up.sh again. It verifies and reuses the existing lab genesis rather than silently generating new keys.

Stop the Codespace from https://github.com/codespaces when you are finished. This stops compute usage. Deleting a Codespace removes its local workspace; do not delete it until you have finished with the lab.

## Troubleshooting

- Docker daemon unavailable: Rebuild the Codespace using the committed Dev Container configuration.
- Build fails or exits with code 137: The free two-core machine may not have enough resources for the Rust build. Do not upgrade to a paid machine. Send the terminal output so the build can be adjusted or split.
- One node fails health checks: Inspect docker compose --project-name evechain-beta-lab --env-file deploy/beta/compose.env -f deploy/docker-compose.beta.yml logs --tail=150.
- Network identity differs: Stop and investigate. Never delete or regenerate keys as a blind fix.
- Public port returns 502: Confirm the node-1 API on port 8080 is healthy and inspect .codespaces/readonly-proxy.log.

## Security boundary

This is a disposable development environment. Four signer keys are generated and stored in one Codespace under one account. The node containers and their peer network share one Docker host. The public proxy is GET-only but exposes public network data. Do not use these keys for any real Beta or Live network, do not grant this lab membership in another network, and do not treat it as decentralised infrastructure.
