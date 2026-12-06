import { bindings, defineConfig, defineWorker } from "cf/config";

const apiUrl =
  process.env.EVECHAIN_API_URL?.trim() || "http://127.0.0.1:8080";

export default defineConfig({
  // This is the account that owns the existing Cloudflare Worker "core".
  // Keep it overridable for deployments migrated to another Cloudflare account.
  accountId:
    process.env.CLOUDFLARE_ACCOUNT_ID ?? "6453cbcbcf07f497921785a013e0c091",
  worker: defineWorker({
    name: "core",
    entrypoint: "vinext/server/fetch-handler",
    compatibilityDate: "2026-12-06",
    compatibilityFlags: ["nodejs_compat"],
    assets: {
      htmlHandling: "none",
      notFoundHandling: "none",
      runWorkerFirst: ["/*", "!/_next/static/*", "!/*/_next/static/*"],
    },
    env: {
      ASSETS: bindings.assets(),
      EVECHAIN_API_URL: bindings.text(apiUrl),
      ...(process.env.ATLAS_ADMIN_TOKEN?.trim()
        ? { ATLAS_ADMIN_TOKEN: bindings.secret() }
        : {}),
      ...(process.env.NETWORK_ADMIN_TOKEN?.trim()
        ? { NETWORK_ADMIN_TOKEN: bindings.secret() }
        : {}),
    },
  }),
});
