import { useState } from "react";
import { activeBackend, initialHidden, visibleData } from "./ManageEngines";
import { servedModels } from "./clientConfigs";
import { deletePreset, loadBootstrap, refreshRuntime, savePreset, startRuntime, stopRuntime } from "./api";
import { defaultRuntime } from "./runtimeSettings";
import { useLaunchCheck } from "./useLaunchCheck";
import { usePresetEditor } from "./usePresetEditor";
import { useRuntimeEvents } from "./useRuntimeEvents";
import type { Backend, BootstrapData, Preset, RuntimeStatus } from "./types";

const initialStatus: RuntimeStatus = {
  launchId: null,
  phase: "stopped",
  backend: null,
  model: null,
  message: "Runtime is offline",
  preset: null,
  startedAt: null,
};

export function useRuntime() {
  const [hidden, setHidden] = useState<string[]>([]);
  const [data, setData] = useState<BootstrapData | null>(null);
  const [status, setStatus] = useState(initialStatus);
  const [output, setOutput] = useState<string | { inspect: Preset }>("");
  const [pendingActions, setPendingActions] = useState(0);
  const [presetBusy, setPresetBusy] = useState(false);

  const { draft, preset, restore, apply, ...editor } = usePresetEditor(data, status.launchId);
  const { logs, error, clearLogs } = useRuntimeEvents(setStatus, (catalog, current, session) => {
    const preference = initialHidden(catalog);
    setHidden(preference);
    setData(catalog);
    setStatus(current);
    restore(visibleData(catalog, preference, activeBackend(current)), current, session);
  });
  // Inspect shares the launch check, and expires as soon as its draft changes.
  const inspecting = typeof output !== "string" && output.inspect === draft;
  const validate = status.phase === "stopped" && draft?.runtime.model;
  const check = useLaunchCheck(validate || inspecting ? draft : null);
  const preview = check.error ? `ERROR: ${check.error}` : check.command ?? "Checking launch…";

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

  const save = async (expected: Preset | null) => {
    if (!preset) return;
    await updatePresets(
      async () => {
        const presets = await savePreset(preset, expected);
        editor.setBaseline(preset);
        return presets;
      },
      `Saved ${preset.runtime.backend} configuration “${preset.name}”.`,
    );
  };

  const remove = (expected: Preset) =>
    updatePresets(
      async () => {
        const presets = await deletePreset(expected);
        if (editor.baseline?.runtime.backend === expected.runtime.backend && editor.baseline.name === expected.name)
          editor.setBaseline(null);
        return presets;
      },
      `Deleted ${expected.runtime.backend} configuration “${expected.name}”.`,
    );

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
      // Reconnect refreshes the supervisor, never the next-launch editor.
      setStatus(next);
      return next.message;
    });

  async function reloadSetup(backend: Backend) {
    const next = await loadBootstrap();
    setData(next);
    setOutput("");
    const files = next.models[backend];
    if (backend !== editor.runtime?.backend || !files.some(file => file.file === editor.runtime?.model)) {
      editor.setRuntime(defaultRuntime(next, backend));
      editor.setPresetName("");
    }
  }

  const actions = {
    check,
    noLogs: data?.noLogs ?? false,
    busy: pendingActions > 0,
    save,
    remove,
    apply: (selected: Preset) => {
      apply(selected);
      setOutput(`Loaded preset: ${selected.name}`);
    },
    inspect: () => {
      if (!draft) return;
      // Files can change while the draft stays the same.
      if (!check.pending) check.retry();
      setOutput({ inspect: draft });
    },
    testEndpoint: () => runLifecycleAction(async () =>
      "Endpoint reachable · " + (await servedModels()).join(", ")),
    start,
    stop,
    reconnect,
  };

  return {
    ...editor,
    data, setData, reloadSetup, hidden, setHidden, presetBusy, status, logs, error, actions,
    output: typeof output === "string" ? output : inspecting ? preview : "",
  };
}
