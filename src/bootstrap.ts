import {
  loadBootstrap,
  loadRuntimeLogs,
  onRuntimeLog,
  onRuntimeStatus,
} from "./api";
import type { RuntimeStatus } from "./types";

export async function loadHostState() {
  const data = await loadBootstrap();
  const logs = await loadRuntimeLogs();
  return { data, logs };
}

/**
 * The caller owns disposal. Clean up a partial subscription on failure.
 */
export async function listenToRuntime({
  onStatus,
  onLog,
}: {
  onStatus: (status: RuntimeStatus) => void;
  onLog: (line: string) => void;
}): Promise<() => void> {
  const subscriptions: (() => void)[] = [];
  const unlisten = () => {
    for (const off of subscriptions) off();
  };
  try {
    subscriptions.push(await onRuntimeStatus(onStatus));
    subscriptions.push(await onRuntimeLog(onLog));
  } catch (reason) {
    unlisten();
    throw reason;
  }
  return unlisten;
}
