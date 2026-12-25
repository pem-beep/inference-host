import { useEffect, useEffectEvent, useMemo, useRef, useState } from "react";
import { rememberEditor, type EditorSession } from "./api";
import { tabs, type Tab } from "./tabs";
import {
  generationDefaults, generationEffortsFor, normalizeRuntime, resolveEffort,
  settingsForPreset, settingsForStatus,
} from "./runtimeSettings";
import type { BootstrapData, GenerationSettings, Preset, RuntimeSettings, RuntimeStatus } from "./types";

// Own the editable values separately from the active server's settings.
export function usePresetEditor(data: BootstrapData | null, launchId: RuntimeStatus["launchId"]) {
  const [tab, setTab] = useState<Tab>("runtime");
  const [runtime, setRuntime] = useState<RuntimeSettings | null>(null);
  const [generation, setGeneration] =
    useState<GenerationSettings>(generationDefaults);
  const [presetName, setPresetName] = useState("");
  // A catalog refresh must never silently advance the version being edited.
  const [baseline, setBaseline] = useState<Preset | null>(null);
  const editor = useRef<{ epoch: number; revision: number } | null>(null);

  function restore(catalog: BootstrapData, status: RuntimeStatus, session?: EditorSession | null) {
    if (session) editor.current = { epoch: session.epoch, revision: 0 };
    if (session?.draft && Object.hasOwn(tabs, session.draft.tab)) setTab(session.draft.tab);
    const restored = settingsForStatus(catalog, status, session?.draft);
    setBaseline(restored === session?.draft?.preset ? session.draft.baseline : null);
    setRuntime(normalizeRuntime(restored.runtime));
    setGeneration(restored.generation ?? generationDefaults);
    setPresetName(restored.name ?? "");
  }

  function apply(preset: Preset) {
    if (!data) return;
    setBaseline(preset);
    setRuntime(normalizeRuntime(settingsForPreset(data, preset)));
    setGeneration(preset.generation);
    setPresetName(preset.name);
  }

  function editRuntime(next: RuntimeSettings) {
    if (next.backend !== runtime?.backend || next.model !== runtime.model) {
      setPresetName("");
      setBaseline(null);
    }
    setRuntime(next);
  }

  // Send edits only. Status and telemetry updates must not write to the draft.
  const remember = useEffectEvent((preset: Preset) => {
    const current = editor.current;
    if (!current) return;
    void rememberEditor(current.epoch, ++current.revision, { tab, preset, baseline, launchId })
      .catch(() => { /* Keep the previous valid draft during incomplete numeric edits. */ });
  });
  useEffect(() => {
    if (runtime) remember({ schemaVersion: 1, name: presetName, runtime, generation });
  }, [runtime, generation, presetName, baseline, tab]);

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
    tab, setTab, runtime, setRuntime: editRuntime, generation, setGeneration, presetName, setPresetName,
    draft, preset, restore, apply, baseline, setBaseline,
  };
}
