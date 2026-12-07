import { bindings, defineConfig, defineWorker } from "cf/config";

const envText = (name: string) => process.env[name]?.trim() ?? "";

const networkBindings = (profile: "BETA" | "LIVE") => {
  const prefix = "EVECHAIN_" + profile;
  const suffixes = [
    "API_URL",
    "API_URLS",
    "MANIFEST_URLS",
    "EXPECTED_NETWORK_ID",
    "EXPECTED_GENESIS_COMMITMENT",
    "EXPECTED_PROTOCOL_VERSION",
    "EXPECTED_QUORUM_THRESHOLD_BPS",
    "EXPECTED_SIGNER_EPOCH",
    "EXPECTED_MANIFEST_SEQUENCE",
    "EXPECTED_PREVIOUS_MANIFEST_HASH",
    "TRUSTED_SIGNERS_JSON",
    "RPC_ALLOWED_HOSTS",
  ];
  return Object.fromEntries(
    suffixes.map((suffix) => [
      prefix + "_" + suffix,
      bindings.text(envText(prefix + "_" + suffix)),
    ]),
  );
};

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
      ...networkBindings("BETA"),
      ...networkBindings("LIVE"),
    },
  }),
});
