# Evechain Explorer

This directory is the standalone Next.js project inside the Evechain Core monorepo. Its application routes live in `src/app/`; shared React components and application services live in `components/` and `lib/`.

## Local development

From the repository root:

```sh
cd app
bun install --frozen-lockfile
bun run dev
```

Set `EVECHAIN_API_URL` to the HTTP API endpoint of the Evechain node the Explorer should query. Administrative routes also require `ATLAS_ADMIN_TOKEN` or `NETWORK_ADMIN_TOKEN`. Keep secrets in the deployment environment, never in committed files.

## Cloudflare project root

For a monorepo deployment, set the Cloudflare project's **Root directory** to `app` (the `/app` directory relative to the repository root). The project manifest, lockfile, Next.js configuration, routes, components and libraries are all contained here.

The Explorer uses dynamic server rendering and Next.js Route Handlers. It is not a static export, so do not use Cloudflare Pages' static Next.js export preset. Use the Cloudflare Workers Next.js deployment path and verify framework compatibility before deploying.

This project currently pins Next.js 14.2.16. Cloudflare's current OpenNext adapter no longer supports Next.js 14; Cloudflare recommends evaluating vinext for Next.js on Workers, but vinext is still in beta. Complete the compatibility assessment and framework migration or upgrade separately before treating the Worker deployment as production-ready. This directory move does not add an unverified Cloudflare runtime adapter.

The backup API currently uses Node.js filesystem operations. A Cloudflare Worker filesystem is not durable application storage; migrate backup persistence to a supported external store such as R2 before relying on backup/restore operations in a hosted Worker.

## References

- [Cloudflare monorepo root-directory configuration](https://developers.cloudflare.com/pages/configuration/monorepos/)
- [Cloudflare Next.js on Workers](https://developers.cloudflare.com/workers/framework-guides/web-apps/nextjs/)
- [Cloudflare OpenNext adapter compatibility](https://developers.cloudflare.com/workers/framework-guides/web-apps/opennext/)
