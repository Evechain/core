# Evechain Explorer

This directory is the standalone Explorer application inside the Evechain Core monorepo. Its App Router routes live in `src/app/`; shared React components and services live in `components/` and `lib/`.

## Local development

Use Node.js 24.22 or later and Bun:

```sh
cd app
bun install --frozen-lockfile
bun run dev
```

Before changing framework or Cloudflare packages, run the compatibility scanner:

```sh
bun run check:compat
```

The app is built with vinext and Vite. The Next.js package remains installed for the framework's public TypeScript declarations and import compatibility; vinext/Vite owns development, production builds and Worker deployment. `bun run build:vinext` creates the Cloudflare Workers build output; `bun run typecheck` checks the TypeScript project.

## Cloudflare Workers Builds

The Worker name is `core`, matching the existing Worker name in the Cloudflare build log.

Configure the Cloudflare Workers Build project as follows:

| Setting | Value |
| --- | --- |
| Root directory | `app` |
| Build command | Leave empty |
| Deploy command | `bun run deploy:vinext` |
| Preview command | `bun run preview:vinext` |

Workers Builds runs the deploy/preview command itself, and those commands build the appropriate production or Preview output. Do not keep `bun run build` as the separate Workers Builds build command; the vinext deploy command owns that build.

Configure the two branch triggers as well:

| Trigger | Branch selection | Command |
| --- | --- | --- |
| Production | `main` only | `bun run deploy:vinext` |
| Preview | All non-`main` branches | `bun run preview:vinext` |

Enable Preview builds for pull requests. A feature-branch commit should use the Preview trigger; it should not be sent to the production trigger. Cloudflare's Builds configuration is separate from this repository, so verify the production branch and Preview trigger in the Worker project's **Settings → Build** page.

These Git/CI settings are stored by Cloudflare Workers Builds, not in the Git repository. Confirm them under the Worker `core` in **Settings → Build**; a repository commit cannot change the connected root directory or command fields. To inspect a failing build, open **Deployment → View Build History** on that same Worker and open the build ID linked from the GitHub check. The Worker is configured in `cloudflare.config.ts`; the Vite plugin and vinext integration are in `vite.config.ts`. The config intentionally starts with no response cache, no data cache and no image optimizer: this Explorer reads live network state and does not currently use Next.js ISR or `next/image`.

### Runtime configuration

Set `EVECHAIN_API_URL` as a Workers Builds environment variable to the publicly reachable HTTPS endpoint of the API embedded in an `evechain-node` that is joined to the intended network. Do not point the Explorer at the detached `evechain-api` executable: it has no consensus backend and cannot serve canonical network state. The fallback `http://127.0.0.1:8080` is for local development only and will not reach a separate node from a deployed Worker.

When an explicit upstream is configured, the browser subscribes to its `/v1/ws` endpoint. The node emits `LEDGER_EVENTS_COMMITTED` after durable local finality and when certified commits arrive through peer synchronization. The Explorer treats WebSocket messages as wake-up notifications and reconciles from the paginated `/v1/ledger/events` API; event hashes are used for deduplication. The WebSocket stream is not a replacement for ledger proofs or certificate verification. A missing upstream leaves the Explorer disconnected; it must not advertise a local fallback as a public network connection.

This deployment configuration currently selects one upstream network per Worker through `EVECHAIN_API_URL`. Beta and Live need their respective real node API endpoints; they must not be inferred from placeholder hostnames or silently mixed.

Administrative endpoints remain disabled unless `ATLAS_ADMIN_TOKEN` or `NETWORK_ADMIN_TOKEN` is supplied as a Workers Builds secret. When present at build/deploy time, the config declares it as a Worker secret binding. Keep these values out of source control and logs. The config only declares the optional secret bindings when the corresponding build secret is present.

For local Cloudflare development, use a private `.dev.vars` file in this directory. Do not commit it.

### Backup behavior

The Explorer backup endpoint is intentionally a `501` response directing operators to `scripts/backup.sh` on the host that owns the node's WAL and checkpoint storage. The Worker cannot provide the node's durable filesystem. The path helper is now pure string validation and does not create directories or write to a local filesystem.

## Compatibility and rollout

vinext is an actively developed compatibility layer and its Cloudflare integration is still evolving. CI runs `vinext check`, a Cloudflare/Vite production build and TypeScript checks, but a successful build is not a substitute for a Cloudflare account deployment and application smoke test. Deploy a Worker Preview first, verify the dashboard and API connectivity, then switch production traffic deliberately.

The Cloudflare project uses the typed `cloudflare.config.ts` format and explicitly targets the account that owns the existing `core` Worker (overridable with `CLOUDFLARE_ACCOUNT_ID`). Cloudflare's current Workers Builds defaults (`npx wrangler deploy` and `npx wrangler preview`) do not deploy that format; use the commands in the table above.

## References

- [vinext Cloudflare deployment](https://vinext.dev/docs/deploying/cloudflare)
- [vinext compatibility scanner](https://github.com/cloudflare/vinext)
- [Cloudflare typed Worker configuration](https://developers.cloudflare.com/workers/configuration/cloudflare-config/)
