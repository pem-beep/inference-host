import type {
  Backend,
  BackendCapability,
  BootstrapData,
  GenerationSettings,
  ModelInfo,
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
  if (runtime.backend === "llama.cpp" && model?.acceleration === "FastMTP") return "FastMTP";
  const spec = runtime.spec || capability.defaultSpec;
  const glimmer = runtime.backend === "llama.cpp" && model?.runtimeDefaults?.backend === "llama.cpp";
  if ((capability.cli && !capability.cli.args.includes("{spec}") && !glimmer) ||
      (runtime.backend === "NInfer" && spec === "none")) return "Engine default";
  if (runtime.backend === "Infernix" && spec !== "none") return spec.toUpperCase() + " (auto draft)";
  if (capability.cli && !glimmer) return spec;
  return specLabel(spec);
}

export const generationDefaults: GenerationSettings = {
  maxTokens: 16384,
  temperature: 0.7,
  topK: 20,
  topP: 0.95,
  minP: 0,
  presencePenalty: 0,
  frequencyPenalty: 0,
  repeatPenalty: 1,
  reasoningEffort: "xhigh",
};

export const formatTokens = (value: number) =>
  value >= 1024 ? `${Math.round(value / 1024)}K` : String(value);

export function settingsForStatus(
  data: BootstrapData,
  status: RuntimeStatus,
): {
  runtime: RuntimeSettings;
  generation?: GenerationSettings;
  name?: string;
} {
  if (status.preset && Object.hasOwn(data.capabilities, status.preset.runtime.backend)) {
    return {
      runtime: {
        ...status.preset.runtime,
        kvCapacity: status.preset.runtime.kvCapacity ?? 0,
        spec:
          status.preset.runtime.spec ||
          data.capabilities[status.preset.runtime.backend].defaultSpec,
      },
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
  const backend: Backend = data.models["llama.cpp"]?.length
    ? "llama.cpp"
    : data.models.NInfer?.length ? "NInfer"
    : Object.keys(data.models).find((id) => data.models[id].length) ?? (data.models["llama.cpp"] ? "llama.cpp" : Object.keys(data.models)[0]);
  return { runtime: defaultRuntime(data, backend) };
}

export function defaultRuntime(
  data: BootstrapData,
  backend: Backend,
  model = data.models[backend][0],
): RuntimeSettings {
  if (model?.runtimeDefaults) return { ...model.runtimeDefaults };
  return {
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
