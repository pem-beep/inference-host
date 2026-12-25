import { byEngine, previewCapabilities } from "./engines";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  BootstrapData,
  EditorDraft,
  EngineImportPreview,
  GpuStats,
  LaunchPlan,
  Preset,
  RuntimeStatus,
} from "./types";

declare global {
  interface Window {
    __TAURI_INTERNALS__?: unknown;
  }
}

const previewData: BootstrapData = {
  engineWarnings: [],
  noLogs: false,
  models: {
    ...byEngine(() => []),
    Infernix: [
      {
        file: "qwen3_8_27b.ninfer",
        id: "qwen3.8-27b",
        label: "qwen3_8_27b.ninfer",
        backend: "Infernix",
        acceleration: null,
      },
    ],
    Strata: [
      {
        file: "strata-orca-iq3_xxs.json",
        id: "orcarouter-qwen3.8-flash-next-uncensored-iq3_xxs",
        label: "Orca IQ3_XXS [Full RAM]",
        backend: "Strata",
        acceleration: "MTP",
      },
    ],
    NInfer: [
      {
        file: "qwen3_8_27b.ninfer",
        id: "qwen3.8-27b",
        label: "qwen3_8_27b.ninfer",
        backend: "NInfer",
        acceleration: null,
      },
    ],
    "llama.cpp": [
      {
        file: "Example-Q4.gguf",
        id: "Example-Q4",
        label: "Example Q4 [FastMTP]",
        backend: "llama.cpp",
        acceleration: "FastMTP",
      },
    ],
  },
  capabilities: previewCapabilities,
  presets: [],
  modelDir: "models",
  status: {
    launchId: null,
    phase: "stopped",
    backend: null,
    model: null,
    message: "Runtime is offline",
    preset: null,
    startedAt: null,
  },
};

export async function loadBootstrap(): Promise<BootstrapData> {
  return window.__TAURI_INTERNALS__
    ? invoke<BootstrapData>("bootstrap")
    : previewData;
}

export type EditorSession = { epoch: number; draft: EditorDraft | null };

export async function openEditor(): Promise<EditorSession | null> {
  if (!window.__TAURI_INTERNALS__) return null;
  return invoke<EditorSession>("open_editor");
}

export function rememberEditor(epoch: number, revision: number, draft: EditorDraft) {
  return invoke<void>("remember_editor", { epoch, revision, draft });
}

export async function pickSetupPath(folder: boolean): Promise<string | null> {
  if (!window.__TAURI_INTERNALS__) throw new Error("Open the desktop app to browse local files.");
  return invoke("pick_setup_path", { folder });
}

export function previewEngineImport(source: string): Promise<EngineImportPreview> {
  return invoke("preview_engine_import", { source });
}

export function installEngine(source: string): Promise<string[]> {
  return invoke("install_engine", { source });
}

export function removeEngine(id: string): Promise<string[]> {
  return invoke("remove_engine", { id });
}

export async function saveSetup(changes: Record<string, string>): Promise<void> {
  if (!window.__TAURI_INTERNALS__) throw new Error("Open the desktop app to save paths.");
  await invoke("save_setup", { changes });
}

export async function savePreset(preset: Preset, expected: Preset | null): Promise<Preset[]> {
  if (!window.__TAURI_INTERNALS__) {
    previewData.presets = [
      ...previewData.presets.filter(
        (item) =>
          item.runtime.backend !== preset.runtime.backend || item.name !== preset.name,
      ),
      preset,
    ].sort((left, right) => left.name.localeCompare(right.name));
    return previewData.presets;
  }
  return invoke<Preset[]>("save_preset", { preset, expected });
}

export async function deletePreset(expected: Preset): Promise<Preset[]> {
  if (!window.__TAURI_INTERNALS__) {
    const { runtime: { backend }, name } = expected;
    previewData.presets = previewData.presets.filter(
      (item) => item.runtime.backend !== backend || item.name !== name,
    );
    return previewData.presets;
  }
  return invoke<Preset[]>("delete_preset", { expected });
}

export async function previewLaunch(preset: Preset): Promise<LaunchPlan> {
  if (!window.__TAURI_INTERNALS__) {
    return {
      program: "llama-server",
      args: ["--model", preset.runtime.model],
      requiresRestart: true,
    };
  }
  return invoke<LaunchPlan>("preview_launch", { preset });
}

export async function startRuntime(preset: Preset): Promise<RuntimeStatus> {
  if (!window.__TAURI_INTERNALS__)
    throw new Error("Runtime controls require the desktop app");
  return invoke<RuntimeStatus>("start_runtime", { preset });
}

export async function stopRuntime(): Promise<RuntimeStatus> {
  if (!window.__TAURI_INTERNALS__) return previewData.status;
  return invoke<RuntimeStatus>("stop_runtime");
}

export async function loadRuntimeLogs(): Promise<string[]> {
  if (!window.__TAURI_INTERNALS__) return [];
  return invoke<string[]>("runtime_logs");
}

export async function refreshRuntime(): Promise<RuntimeStatus> {
  if (!window.__TAURI_INTERNALS__) return previewData.status;
  return invoke<RuntimeStatus>("refresh_runtime");
}

export function onRuntimeStatus(
  callback: (status: RuntimeStatus) => void,
): Promise<UnlistenFn> {
  if (!window.__TAURI_INTERNALS__) return Promise.resolve(() => undefined);
  return listen<RuntimeStatus>("runtime-status", (event) =>
    callback(event.payload),
  );
}

export function onRuntimeLog(
  callback: (line: string) => void,
): Promise<UnlistenFn> {
  if (!window.__TAURI_INTERNALS__) return Promise.resolve(() => undefined);
  return listen<string>("runtime-log", (event) => callback(event.payload));
}

export async function queryGpuStats(): Promise<GpuStats | null> {
  if (!window.__TAURI_INTERNALS__) return null;
  return invoke<GpuStats | null>("gpu_stats");
}
