import { lazy, Suspense } from "react";
import type { Tab } from "./tabs";
import type { BootstrapData, RuntimeStatus } from "./types";

const Inventory = lazy(() => import("./Inventory"));
const Track = lazy(() => import("./Track").then((m) => ({ default: m.Track })));

export function TabViews({ tab, data, status, logs, ...inventory }: {
  tab: Tab;
  data: BootstrapData;
  status: RuntimeStatus;
  logs: string[];
  onSelect: (backend: string, file?: string) => void;
  onDockerInventory: (names: string[] | null) => void;
  onDockerBusy: (busy: boolean) => void;
  onCatalogueChanged: (data: BootstrapData) => void;
}) {
  return (
    <Suspense fallback={<p role="status">Loading…</p>}>
      {(tab === "engines" || tab === "models") && (
        <Inventory key={tab} tab={tab} data={data} status={status} {...inventory} />
      )}
      {tab === "track" && <Track capabilities={data.capabilities} logs={logs} status={status} noLogs={data.noLogs} />}
    </Suspense>
  );
}
