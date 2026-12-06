# Evechain Explorer

The public Evechain Explorer is a read-only observer of the Beta and Live networks. It displays network identity, public infrastructure, protocol records, canonical ledger activity and verification evidence. It is not a participant wallet, signer console, node operator dashboard or transaction submission client.

## Local development

Use Node.js 24.22 or later and Bun:

```sh
cd app
bun install --frozen-lockfile
bun run dev
```

For a local node, set `EVECHAIN_API_URL=http://127.0.0.1:8080` in a private `.env.local`. This single-endpoint override is accepted only when `NODE_ENV=development`.

## Beta and Live API configuration

Production deployments require two separate, publicly reachable HTTPS API endpoints:

| Variable | Purpose |
| --- | --- |
| `EVECHAIN_BETA_API_URL` | API endpoint for the Beta network |
| `EVECHAIN_LIVE_API_URL` | API endpoint for the Live network |

Configure both variables in the Cloudflare Workers Build environment. The Beta and Live endpoints must be node-embedded public APIs attached to synchronized Evechain nodes. The standalone API executable has no consensus backend and must not be used as a network data source.

The Explorer validates the returned network profile, network ID and genesis commitment before showing any network records. A profile mismatch or missing identity makes that endpoint unavailable in the interface. Production does not fall back to `127.0.0.1` or to a generic endpoint that could mix Beta and Live data.

## Build and checks

```sh
bun run check:compat
bun run typecheck
bun run lint
bun run build:vinext
```

The application is built with vinext and Vite. The Next.js package remains installed for public TypeScript declarations and import compatibility; vinext/Vite owns development, production builds and Worker deployment.

## Cloudflare Workers Builds

| Setting | Value |
| --- | --- |
| Root directory | `app` |
| Build command | Leave empty |
| Deploy command | `bun run deploy:vinext` |
| Preview command | `bun run preview:vinext` |

Configure production for `main` only and enable Preview builds for pull requests and other branches. Feature branches must deploy to Preview, never production.

## Data and verification model

The interface reads the node's public explorer snapshot and paginated canonical ledger event endpoint. Activity updates are polled and deduplicated by stable event identifiers; the history API remains the source of catch-up after missed updates. The Explorer does not treat an unreachable endpoint as an empty network.

A verification result is shown only when the upstream API provides the required evidence. Missing proof material is not represented as a successful verification. Projection and Web4 record sections disclose when the current authoritative snapshot does not expose their detailed records rather than fabricating data from compatibility libraries.

The Worker cannot access a node's durable filesystem. Backups and operator maintenance belong on the host running the node, outside this public Explorer.
