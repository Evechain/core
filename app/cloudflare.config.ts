import { bindings, defineConfig, defineWorker } from "cf/config";

const betaApiUrl = process.env.EVECHAIN_BETA_API_URL?.trim() ?? "";
const liveApiUrl = process.env.EVECHAIN_LIVE_API_URL?.trim() ?? "";

export default defineConfig({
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
      EVECHAIN_BETA_API_URL: bindings.text(betaApiUrl),
      EVECHAIN_LIVE_API_URL: bindings.text(liveApiUrl),
    },
  }),
});
