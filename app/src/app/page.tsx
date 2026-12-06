import { PublicExplorer } from "@/components/PublicExplorer";
import { fetchNetworkExplorerSnapshot } from "@/lib/server/network-proxy";

export const runtime = "nodejs";
export const dynamic = "force-dynamic";

type NetworkProfile = "BETA" | "LIVE";

function resolveProfile(value: unknown): NetworkProfile {
  return String(value ?? "beta").toUpperCase() === "LIVE" ? "LIVE" : "BETA";
}

export default async function HomePage({
  searchParams,
}: {
  searchParams?: Promise<{ network?: string; tab?: string; id?: string }> |
    { network?: string; tab?: string; id?: string };
}) {
  const params: { network?: string; tab?: string; id?: string } = searchParams
    ? await Promise.resolve(searchParams)
    : {};
  const profile = resolveProfile(params.network);
  const snapshot = await fetchNetworkExplorerSnapshot(profile);

  return (
    <PublicExplorer
      initialSnapshot={snapshot}
      initialProfile={profile}
      initialTab={params.tab}
      initialFocusId={params.id}
    />
  );
}
