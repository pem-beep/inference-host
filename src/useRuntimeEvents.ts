import { useEffect, useEffectEvent, useRef, useState } from "react";
import { openEditor, type EditorSession } from "./api";
import { listenToRuntime, loadHostState } from "./bootstrap";
import type { BootstrapData, RuntimeStatus } from "./types";

type OnOpen = (data: BootstrapData, status: RuntimeStatus, session: EditorSession | null) => void;
const LOG_LIMIT = 1000;

// Subscribe before loading the snapshot. A status event received during
// bootstrap takes precedence over the potentially older snapshot.
export function useRuntimeEvents(onStatus: (value: RuntimeStatus) => void, onOpen: OnOpen) {
  const initialize = useEffectEvent(onOpen);
  const [logs, setLogs] = useState<string[]>([]);
  const [error, setError] = useState("");
  const logsRef = useRef<string[]>([]);
  const muted = useRef(true);
  const logTimer = useRef<number | undefined>(undefined);
  function clearLogs() {
    clearTimeout(logTimer.current);
    logTimer.current = undefined;
    logsRef.current = [];
    setLogs([]);
  }

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;
    let liveStatus: RuntimeStatus | undefined;

    async function boot() {
      try {
        unlisten = await listenToRuntime({
          onStatus: (next) => {
            if (disposed) return;
            liveStatus = next;
            onStatus(next);
          },
          onLog: (line) => {
            if (disposed || muted.current) return;
            const buffer = logsRef.current;
            buffer.push(line);
            if (buffer.length > LOG_LIMIT) buffer.shift();
            logTimer.current ??= window.setTimeout(() => {
              logTimer.current = undefined;
              if (!disposed && !muted.current) setLogs(logsRef.current.slice());
            }, 125);
          },
        });
        if (disposed) {
          unlisten();
          return;
        }
        const [host, session] = await Promise.all([loadHostState(), openEditor()]);
        if (disposed) return;
        const currentStatus = liveStatus ?? host.data.status;
        initialize(host.data, currentStatus, session);
        muted.current = host.data.noLogs;
        logsRef.current = muted.current ? [] : host.logs.slice(-LOG_LIMIT);
        setLogs(logsRef.current.slice());
      } catch (reason) {
        if (!disposed) {
          unlisten?.();
          unlisten = undefined;
          setError(String(reason));
        }
      }
    }

    void boot();
    return () => {
      disposed = true;
      clearTimeout(logTimer.current);
      logTimer.current = undefined;
      unlisten?.();
    };
  }, [onStatus]);

  return { logs, error, clearLogs };
}
