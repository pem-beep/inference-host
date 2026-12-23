import { activeBackend, initialHidden, visibleData } from "./ManageEngines";
import { servedModels } from "./clientConfigs";
import { tabs, type Tab } from "./tabs";
import { useEffect, useEffectEvent, useMemo, useRef, useState } from "react";
import {
  loadBootstrap,
  deletePreset,
  openEditor,
  previewLaunch,
  refreshRuntime,
  rememberEditor,
  savePreset,
  startRuntime,
  stopRuntime,
} from "./api";
import { listenToRuntime, loadPanel } from "./bootstrap";
import {
  defaultRuntime,
  generationDefaults,
  normalizeRuntime,
  generationEffortsFor,
  resolveEffort,
  settingsForStatus,
} from "./runtimeSettings";
import type {
  Backend,
  BootstrapData,
  GenerationSettings,
  Preset,
  RuntimeSettings,
  RuntimeStatus,
} from "./types";

const initialStatus: RuntimeStatus = {
  phase: "stopped",
  backend: null,
  model: null,
  message: "Runtime is offline",
  preset: null,
  startedAt: null,
};

// The same Rust planner validates preview, launch and the inline check.
// Match the result to the exact inputs, including a refreshed catalog.
function useLaunchCheck(preset: Preset | null) {
  const [attempt, setAttempt] = useState(0);
  const [result, setResult] = useState<{ preset: Preset; attempt: number; error: string }>();
  useEffect(() => {
    if (!preset) return;
    let active = true;
    const timer = setTimeout(async () => {
      let error = "";
      try { await previewLaunch(preset); }
      catch (reason) { error = String(reason) || "Could not check launch settings."; }
      if (active) setResult({ preset, attempt, error });
    }, 160);
    return () => { active = false; clearTimeout(timer); };
  }, [preset, attempt]);
  const current = result?.preset === preset && result?.attempt === attempt;
  return {
    pending: !!preset && !current,
    error: current ? result?.error : undefined,
    retry: () => setAttempt(n => n + 1),
  };
}

export function useRuntime() {
  const [tab, setTab] = useState<Tab>("control");
  const [hidden, setHidden] = useState<string[]>([]);
  const [data, setData] = useState<BootstrapData | null>(null);
  const [runtime, setRuntime] = useState<RuntimeSettings | null>(null);
  const [generation, setGeneration] =
    useState<GenerationSettings>(generationDefaults);
  const [presetName, setPresetName] = useState("");
  const [status, setStatus] = useState(initialStatus);
  const [logs, setLogs] = useState<string[]>([]);
  const [output, setOutput] = useState("");
  const [error, setError] = useState("");
  const [pendingActions, setPendingActions] = useState(0);
  const [presetBusy, setPresetBusy] = useState(false);
  const editor = useRef<{ epoch: number; revision: number } | null>(null);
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
            setStatus(next);
          },
          onLog: (line) => {
            if (disposed || muted.current) return;
            const buffer = logsRef.current;
            buffer.push(line);
            if (buffer.length > 1000) buffer.shift();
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
        const [panel, session] = await Promise.all([loadPanel(), openEditor()]);
        if (disposed) return;
        const currentStatus = liveStatus ?? panel.data.status;
        const preference = initialHidden(panel.data);
        const visible = visibleData(panel.data, preference, activeBackend(currentStatus));
        const restored = settingsForStatus(visible, currentStatus, session?.draft);
        if (session) editor.current = { epoch: session.epoch, revision: 0 };
        if (session?.draft && Object.hasOwn(tabs, session.draft.tab)) setTab(session.draft.tab);
        setHidden(preference);
        setData(panel.data);
        setStatus(currentStatus);
        muted.current = panel.data.noLogs;
        logsRef.current = muted.current ? [] : panel.logs.slice(-1000);
        setLogs(logsRef.current.slice());
        setRuntime(normalizeRuntime(restored.runtime));
        if (restored.generation) setGeneration(restored.generation);
        if (restored.name) setPresetName(restored.name);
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
  }, []);

  // Send edits only. Status and telemetry updates must not write to the draft.
  const remember = useEffectEvent((preset: Preset) => {
    const current = editor.current;
    if (!current) return;
    void rememberEditor(current.epoch, ++current.revision, { tab, preset, startedAt: status.startedAt })
      .catch(() => { /* Keep the previous valid draft during incomplete numeric edits. */ });
  });
  useEffect(() => {
    if (runtime) remember({ schemaVersion: 1, name: presetName, runtime, generation });
  }, [runtime, generation, presetName, tab]);

  const draft = useMemo<Preset | null>(() => runtime && data ? ({
    schemaVersion: 1,
    name: runtime.model,
    runtime,
    generation: {
      ...generation,
      reasoningEffort: resolveEffort(
        generationEffortsFor(data?.capabilities[runtime.backend]),
        generation.reasoningEffort,
      ),
    },
  }) : null, [runtime, generation, data]);

  const check = useLaunchCheck(status.phase === "stopped" && draft?.runtime.model ? draft : null);
  const preset = draft && { ...draft, name: presetName.trim() || draft.name };

  const runAction = async (action: () => Promise<string>) => {
    try {
      setOutput(await action());
    } catch (reason) {
      setOutput(`ERROR: ${String(reason)}`);
    }
  };

  const runLifecycleAction = async (action: () => Promise<string>) => {
    setPendingActions((count) => count + 1);
    try {
      await runAction(action);
    } finally {
      setPendingActions((count) => count - 1);
    }
  };

  const updatePresets = async (request: () => Promise<Preset[]>, message: string) => {
    if (presetBusy) return;
    setPresetBusy(true);
    try {
      await runAction(async () => {
        const presets = await request();
        setData((current) => current && { ...current, presets });
        return message;
      });
    } finally {
      setPresetBusy(false);
    }
  };

  const save = async () => {
    if (!preset) return;
    await updatePresets(
      () => savePreset(preset),
      `Saved ${preset.runtime.backend} configuration “${preset.name}”.`,
    );
  };

  const remove = (backend: Backend, name: string) =>
    updatePresets(
      () => deletePreset(backend, name),
      `Deleted ${backend} configuration “${name}”.`,
    );

  const apply = (preset: Preset) => {
    if (!data) return;
    setRuntime(
      normalizeRuntime({
        ...preset.runtime,
        kvCapacity: preset.runtime.kvCapacity ?? 0,
        spec:
          preset.runtime.spec ||
          data.capabilities[preset.runtime.backend].defaultSpec,
      }),
    );
    setGeneration(preset.generation);
    setPresetName(preset.name);
    setOutput(`Loaded preset: ${preset.name}`);
  };

  const inspect = async () => {
    if (!preset) return;
    await runAction(async () => {
      const plan = await previewLaunch(preset);
      return [plan.program, ...plan.args].join(" ");
    });
  };

  const start = async () => {
    if (!preset || check.pending || check.error) return;
    await runLifecycleAction(async () => {
      clearLogs();
      setOutput("Starting runtime...");
      const next = await startRuntime(preset);
      setStatus(next);
      return next.message;
    });
  };

  // Stop stays available during startup, which the supervisor can cancel.
  const stop = () =>
    runLifecycleAction(async () => {
      const next = await stopRuntime();
      setStatus(next);
      return next.message;
    });

  const reconnect = () =>
    runLifecycleAction(async () => {
      const next = await refreshRuntime();
      setStatus(next);
      if (data) {
        const restored = settingsForStatus(data, next);
        setRuntime(normalizeRuntime(restored.runtime));
        if (restored.generation) setGeneration(restored.generation);
        if (restored.name) setPresetName(restored.name);
      }
      return next.message;
    });

  async function reloadSetup(backend: Backend) {
    const next = await loadBootstrap();
    setData(next);
    setOutput("");
    const files = next.models[backend];
    if (backend !== runtime?.backend || !files.some(file => file.file === runtime.model)) {
      setRuntime(defaultRuntime(next, backend));
      setPresetName("");
    }
  }

  const actions = {
    check,
    noLogs: data?.noLogs ?? false,
    busy: pendingActions > 0,
    save,
    remove,
    apply,
    inspect,
    testEndpoint: () => runLifecycleAction(async () =>
      "Endpoint reachable · " + (await servedModels()).join(", ")),
    start,
    stop,
    reconnect,
  };

  return {
    tab,
    setTab,
    data,
    reloadSetup,
    hidden,
    setHidden,
    setData,
    runtime,
    setRuntime,
    generation,
    setGeneration,
    presetName,
    setPresetName,
    presetBusy,
    status,
    logs,
    logsRef,
    output,
    error,
    actions,
  };
}
