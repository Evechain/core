import { AtlasWorkbench } from "@/components/AtlasWorkbench";
import {
  fetchNetworkExplorerSnapshot,
  getNetworkWebSocketUrl,
  mapNetworkSnapshotToWorkbenchProps,
} from "@/lib/server/network-proxy";

export const runtime = "nodejs";
export const dynamic = "force-dynamic";

export default async function HomePage({
  searchParams,
}: {
  searchParams?: Promise<{ tab?: string; id?: string }> | { tab?: string; id?: string };
}) {
  const resolvedParams = searchParams ? await Promise.resolve(searchParams) : {};
  const snapshot = await fetchNetworkExplorerSnapshot();
  const props = mapNetworkSnapshotToWorkbenchProps(snapshot);

  return (
    <AtlasWorkbench
      {...props}
      initialTab={resolvedParams.tab}
      initialFocusId={resolvedParams.id}
      initialWsUrl={getNetworkWebSocketUrl()}
    />
  );
}
