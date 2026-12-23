import { useEffect, useEffectEvent, useMemo, useRef, useState } from "react";
import { rememberEditor, type EditorSession } from "./api";
import { tabs, type Tab } from "./tabs";
import {
  generationDefaults, generationEffortsFor, normalizeRuntime, resolveEffort,
  settingsForPreset, settingsForStatus,
} from "./runtimeSettings";
import type { BootstrapData, GenerationSettings, Preset, RuntimeSettings, RuntimeStatus } from "./types";

// Own the editable values separately from the active server's settings.
export function usePresetEditor(data: BootstrapData | null, startedAt: RuntimeStatus["startedAt"]) {
  const [tab, setTab] = useState<Tab>("control");
  const [runtime, setRuntime] = useState<RuntimeSettings | null>(null);
  const [generation, setGeneration] =
    useState<GenerationSettings>(generationDefaults);
  const [presetName, setPresetName] = useState("");
  const editor = useRef<{ epoch: number; revision: number } | null>(null);

  function restore(catalog: BootstrapData, status: RuntimeStatus, session?: EditorSession | null) {
    if (session) editor.current = { epoch: session.epoch, revision: 0 };
    if (session?.draft && Object.hasOwn(tabs, session.draft.tab)) setTab(session.draft.tab);
    const restored = settingsForStatus(catalog, status, session?.draft);
    setRuntime(normalizeRuntime(restored.runtime));
    if (restored.generation) setGeneration(restored.generation);
    if (restored.name) setPresetName(restored.name);
  }

  function apply(preset: Preset) {
    if (!data) return;
    setRuntime(normalizeRuntime(settingsForPreset(data, preset)));
    setGeneration(preset.generation);
    setPresetName(preset.name);
  }

  // Send edits only. Status and telemetry updates must not write to the draft.
  const remember = useEffectEvent((preset: Preset) => {
    const current = editor.current;
    if (!current) return;
    void rememberEditor(current.epoch, ++current.revision, { tab, preset, startedAt })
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
        generationEffortsFor(data.capabilities[runtime.backend]),
        generation.reasoningEffort,
      ),
    },
  }) : null, [runtime, generation, data]);

  // Renaming a preset must not restart the launch check.
  const preset = draft && { ...draft, name: presetName.trim() || draft.name };
  return {
    tab, setTab, runtime, setRuntime, generation, setGeneration, presetName, setPresetName,
    draft, preset, restore, apply,
  };
}
