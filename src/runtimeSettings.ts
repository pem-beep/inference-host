import defaults from "./generationDefaults.json" with { type: "json" };
import type {
  Backend,
  BackendCapability,
  BootstrapData,
  EditorDraft,
  EngineControl,
  EngineControlValue,
  GenerationSettings,
  GenerationToken,
  ModelInfo,
  Preset,
  RuntimeSettings,
  RuntimeStatus,
} from "./types";

export const contexts = [
  4096, 8192, 16384, 32768, 49152, 65536, 81920, 98304, 114688, 131072, 196608,
  262144,
];
export const outputs = [512, 1024, 2048, 4096, 8192, 16384, 32768, 65536];
export const kvCapacities = [
  0, 8192, 16384, 32768, 49152, 65536, 98304, 131072, 196608, 262144,
];

export const specLabel = (spec: string) => {
  if (spec === "none") return "OFF";
  if (spec === "mtp") return "MTP (K=3)";
  if (spec === "mtp4") return "MTP (K=4)";
  if (spec === "dflash") return "DFlash (K=7)";
  return spec === "dflash2" ? "DFlash2 (K=7)" : spec;
};

// A stored "none" can be a placeholder when the launch template omits
// speculation. Never use a pack's capabilities as evidence of activity.
export function speculationSetting(
  runtime: RuntimeSettings, capability?: BackendCapability, model?: ModelInfo,
) {
  if (!capability) return "Unknown";
  if (runtime.backend === "Basalt") {
    const { drafter, draftWindow } = runtime.controls ?? {};
    if (drafter === "off") return "Off";
    const mode = drafter === "mtp" ? "MTP" : drafter === "dflash2" ? "DFlash2" : "Automatic";
    return typeof draftWindow === "number" ? `${mode} · window ${draftWindow}` : mode;
  }
  const spec = runtime.spec || capability.defaultSpec;
  if (runtime.backend === "llama.cpp") {
    if (spec === "fastMtp" || model?.acceleration === "FastMTP") return "FastMTP";
    return spec === "none" ? "Engine default" : specLabel(spec);
  }
  if ((capability.cli && !capability.cli.args.includes("{spec}")) ||
      (runtime.backend === "NInfer" && spec === "none")) return "Engine default";
  if (runtime.backend === "Infernix" && spec !== "none") return spec.toUpperCase() + " (auto draft)";
  if (capability.cli) return spec;
  return specLabel(spec);
}

export const generationDefaults = defaults as GenerationSettings;

// Stored placeholders for fixed CLI arguments aren't evidence of server limits.
export function runtimeBindings(cap?: BackendCapability) {
  const args = cap?.cli?.args;
  const sends = (token: string) => !!cap && (!args || args.includes(token));
  const total = sends("{totalContext}");
  const slots = sends("{concurrency}");
  return {
    context: sends("{context}") || (total && slots),
    pool: total || (sends("{context}") && slots),
    slots,
    multiplier: total && !slots,
    kv: sends("{kv}"),
    spec: sends("{spec}"),
  };
}

// Read the same bindings the Rust planner and configuration writer use.
export function generationBinding(
  runtime: RuntimeSettings, cap: BackendCapability, field: keyof GenerationSettings, piConfigured = false,
) {
  const token: GenerationToken = `{${field}}`;
  const optional = cap.cli?.optionalArgs?.find(([, value]) => value === token)?.[0];
  const enabled = !!optional && !!runtime.generationOverrides?.includes(token);
  const launch = enabled || cap.cli?.args.includes(token) || cap.adapterArgs?.some(([, value]) => value === token);
  const destination = launch ? "Server"
    : cap.samplingConfig?.[field] ? "Config"
    : field === "maxTokens" && runtimeBindings(cap).context ? "Client limit"
    : field === "temperature" && piConfigured ? "Pi config" : "Saved only";
  return { token, optional, enabled, destination };
}

const generationLabels = {
  maxTokens: "Maximum response", temperature: "Temperature", topP: "Top P",
  minP: "Min P", topK: "Top K", reasoningEffort: "Reasoning effort",
  presencePenalty: "Presence penalty", frequencyPenalty: "Frequency penalty", repeatPenalty: "Repeat penalty",
};

export function generationFields(
  runtime: RuntimeSettings, cap: BackendCapability, generation: GenerationSettings, piConfigured = false,
) {
  return (Object.keys(generationLabels) as (keyof GenerationSettings)[]).map(key => ({
    key, label: generationLabels[key],
    value: key === "reasoningEffort" ? resolveEffort(generationEffortsFor(cap), generation.reasoningEffort) : generation[key],
    ...generationBinding(runtime, cap, key, piConfigured),
  }));
}

export function setOverride(runtime: RuntimeSettings, token: GenerationToken, enabled: boolean): RuntimeSettings {
  const overrides = new Set(runtime.generationOverrides);
  if (enabled) overrides.add(token);
  else overrides.delete(token);
  return { ...runtime, generationOverrides: [...overrides] };
}

export function controlActive({ when }: EngineControl, runtime: RuntimeSettings) {
  if (!when) return true;
  const saved = runtime.controls ?? {};
  const parent = Object.hasOwn(saved, when.control) ? saved[when.control] : undefined;
  return "equals" in when ? parent === when.equals : parent !== when.notEquals;
}

export function setEngineControl(runtime: RuntimeSettings, id: string, value?: EngineControlValue): RuntimeSettings {
  const controls = { ...runtime.controls };
  if (value === undefined) delete controls[id];
  else controls[id] = value;
  const next = { ...runtime };
  if (Object.keys(controls).length) next.controls = controls;
  else delete next.controls;
  return next;
}

// Warnings describe reviewed builds. Keep other builds and older presets usable.
export function samplingWarnings(runtime: RuntimeSettings, g: GenerationSettings): string[] {
  const warnings: string[] = [];
  if (runtime.backend === "NInfer" && g.topK > 20)
    warnings.push("NInfer accepts Top K from 0 to 20. Zero selects 20.");
  if (runtime.backend === "Infernix" && g.topK > 20)
    warnings.push("Infernix accepts Top K up to 20 for most models and 64 for Muse.");
  if (runtime.backend === "Strata") {
    if (g.topK < 1 || g.topK > 64) warnings.push("Strata requires Top K from 1 to 64.");
    if (g.topP <= 0) warnings.push("Strata requires Top P above zero.");
    if (g.presencePenalty < 0 || g.frequencyPenalty < 0)
      warnings.push("Strata requires nonnegative presence and frequency penalties.");
  }
  if (runtime.backend === "Basalt" && runtime.generationOverrides?.includes("{topP}") && g.topP <= 0)
    warnings.push("Basalt requires Top P above zero. Use 1 to disable the cutoff.");
  return warnings;
}

export const formatTokens = (value: number) =>
  value >= 1024 ? `${Math.round(value / 1024)}K` : String(value);

export function kvSetting(runtime: RuntimeSettings, cap?: BackendCapability) {
  const tokens = (n: number) => n % 1024 === 0 ? formatTokens(n) : n.toLocaleString();
  if (cap?.cli?.kvPoolFlag) {
    const pool = runtime.kvPool;
    const value = pool === "full" ? "Full reservation" : pool == null ? "Dynamic" : `${tokens(pool)} reserved`;
    return { label: "KV reservation", value };
  }
  if (runtime.backend === "NInfer") {
    const gib = runtime.contextCapacityGib ?? 6;
    return { label: "Context pool", value: gib ? `${gib} GiB` : "Auto" };
  }
  if (runtime.backend === "Infernix") {
    return { label: "KV capacity", value: runtime.kvCapacity ? `${tokens(runtime.kvCapacity)} tokens` : "Auto" };
  }
  return undefined;
}

export function enginePathKey(id: string, capability: BackendCapability, model?: ModelInfo) {
  if (id === "Strata") return "STRATA_DIR";
  if (id === "Infernix") return "INFERNIX_SERVER";
  if (id === "llama.cpp" && model?.acceleration === "FastMTP") return "FAST_MTP_SERVER";
  return capability.cli?.docker ? undefined : capability.cli?.env;
}

function configuredModel(data: BootstrapData, id: string) {
  const cap = data.capabilities[id];
  return data.models[id].find(model => {
    if (id === "NInfer") return !!data.ninferDocker;
    if (cap.cli?.docker) return true;
    const key = enginePathKey(id, cap, model);
    return key && data.enginePaths?.[key]?.exists;
  });
}

export function needsSetup(data: BootstrapData) {
  // The browser preview has no desktop paths. Never interrupt a running server,
  // an existing installation, or a configured single-file Docker engine.
  return data.status.phase === "stopped" && !!data.enginePaths
    && !data.presets.length && !data.ninferDocker && !data.lockedKeys?.includes("INFERENCE_HOST_SETTINGS")
    && !Object.keys(data.enginePaths).length
    && !Object.keys(data.capabilities).some(id => configuredModel(data, id));
}

// Applying a saved preset and reconnecting to it must handle legacy fields identically.
export function settingsForPreset(data: BootstrapData, { runtime }: Preset): RuntimeSettings {
  return {
    ...runtime,
    kvCapacity: runtime.kvCapacity ?? 0,
    spec: runtime.spec || data.capabilities[runtime.backend].defaultSpec,
  };
}

export function settingsForStatus(
  data: BootstrapData,
  status: RuntimeStatus,
  editor?: EditorDraft | null,
): {
  runtime: RuntimeSettings;
  generation?: GenerationSettings;
  name?: string;
} {
  if (editor) {
    const { backend, model } = editor.preset.runtime;
    const available = Object.hasOwn(data.capabilities, backend) &&
      data.models[backend]?.some(file => file.file === model);
    // The next launch can use a different model from the one currently running.
    const sameSession = status.launchId != null && status.launchId === editor.launchId;
    // The draft only seeds the editor. A new launch or external server takes precedence.
    if (available && (status.phase === "stopped" || sameSession)) return editor.preset;
  }
  if (status.preset && Object.hasOwn(data.capabilities, status.preset.runtime.backend)) {
    return {
      runtime: settingsForPreset(data, status.preset),
      generation: status.preset.generation,
      name: status.preset.name,
    };
  }
  if (status.model) {
    const ids = Object.keys(data.models) as Backend[];
    for (const backend of new Set([status.backend, ...ids])) {
      if (!backend || !Object.hasOwn(data.models, backend)) continue;
      const model = data.models[backend]?.find(
        (item) => item.id === status.model || item.file === status.model,
      );
      if (model) {
        return {
          runtime: {
            ...defaultRuntime(data, backend, model),
            model: model.file,
            modelId: model.id,
          },
        };
      }
    }
  }
  // In a mixed library prefer a configured server over the first extension match.
  if (data.enginePaths) {
    for (const id of new Set(["llama.cpp", ...Object.keys(data.capabilities)])) {
      if (!data.capabilities[id]) continue;
      const model = configuredModel(data, id);
      if (model) return { runtime: defaultRuntime(data, id, model) };
    }
  }
  const backend: Backend = data.models["llama.cpp"]?.length
    ? "llama.cpp"
    : data.models.NInfer?.length ? "NInfer"
    : Object.keys(data.models).find((id) => data.models[id].length) ?? (data.models["llama.cpp"] ? "llama.cpp" : Object.keys(data.models)[0]);
  return { runtime: defaultRuntime(data, backend) };
}

export function defaultRuntime(
  data: BootstrapData,
  backend: Backend,
  model = (data.enginePaths && configuredModel(data, backend)) || data.models[backend][0],
): RuntimeSettings {
  const runtime: RuntimeSettings = model?.runtimeDefaults ? { ...model.runtimeDefaults } : {
    backend,
    model: model?.file || "",
    modelId: model?.id || "",
    context: data.capabilities[backend].defaultContext ?? 65536,
    concurrency: data.capabilities[backend].defaultConcurrency ?? 1,
    kvType: data.capabilities[backend].defaultKvType,
    kvCapacity: backend === "Infernix" ? 65536 : 0,
    embeddingHost: false,
    spec: data.capabilities[backend].defaultSpec,
  };
  // Seed new selections only. Loading an older preset must never add launch flags.
  const controls: Record<string, EngineControlValue> = {};
  for (const control of data.capabilities[backend].cli?.controls ?? []) {
    if (control.default !== undefined) controls[control.id] = control.default;
  }
  if (Object.keys(controls).length) runtime.controls = { ...controls, ...runtime.controls };
  return runtime;
}

// Runtime and the catalog must produce the same draft for the same selection.
export function selectRuntimeModel(
  data: BootstrapData, current: RuntimeSettings, backend: Backend, file: string, reapply = false,
): RuntimeSettings {
  if (!reapply && current.backend === backend && current.model === file) return current;
  const model = data.models[backend]?.find(item => item.file === file);
  if (!model) return current;
  if (current.backend !== backend) return defaultRuntime(data, backend, model);
  const unprofiled = backend === "llama.cpp" ? { ...current, spec: "none", vision: false } : current;
  return {
    ...(model.runtimeDefaults ?? unprofiled),
    generationOverrides: current.generationOverrides,
    controls: current.controls,
    kvPool: current.kvPool,
    model: model.file,
    modelId: model.id,
  };
}

const allEfforts: GenerationSettings["reasoningEffort"][] = ["none", "low", "medium", "high", "xhigh"];

export function generationEffortsFor(capability?: BackendCapability) {
  return capability?.generationEfforts ?? allEfforts.slice(1);
}

export function resolveEffort(
  efforts: GenerationSettings["reasoningEffort"][],
  requested: GenerationSettings["reasoningEffort"],
): GenerationSettings["reasoningEffort"] {
  // Prefer the next supported level, then the highest available.
  return allEfforts.slice(allEfforts.indexOf(requested)).find((v) => efforts.includes(v))
    ?? [...allEfforts].reverse().find((v) => efforts.includes(v)) ?? "none";
}

export function normalizeRuntime(runtime: RuntimeSettings): RuntimeSettings {
  return {
    ...runtime,
    kvCapacity:
      (runtime.kvCapacity ?? 0) > 0
        ? Math.max(runtime.kvCapacity ?? 0, runtime.context)
        : 0,
  };
}
