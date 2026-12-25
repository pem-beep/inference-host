export type Backend = string;

export type EngineControlValue = number | string | boolean;
export type EngineControl = {
  id: string;
  label: string;
  flag: string;
  when?: { control: string } & ({ equals: string | boolean } | { notEquals: string | boolean });
} & (
  | { type: "integer" | "number"; min?: number; max?: number; default?: number; inactiveValue?: number }
  | { type: "choice"; options: string[]; default?: string; omit?: string }
  | { type: "boolean"; default?: boolean }
);

export interface ModelInfo {
  sizeBytes?: number | null;
  file: string;
  id: string;
  label: string;
  backend: Backend;
  acceleration: string | null;
  canSelectDrafter?: boolean;
  draftPresent?: boolean;
  projectorPresent?: boolean;
  runtimeDefaults?: RuntimeSettings;
}

export interface BackendCapability {
  summary: string;
  /** Built-in Rust adapters only. Other engines bind generation through cli. */
  adapterArgs?: string[][];
  samplingConfig?: Partial<Record<keyof GenerationSettings, string>>;
  cli?: {
    metrics?: "basalt" | "llama.cpp" | null;
    extension: string;
    env: string;
    workingDir?: "bin" | "parent" | null;
    args: string[];
    /** Flag and generation token pairs validated by the Rust registry. */
    optionalArgs?: string[][];
    kvPoolFlag?: string;
    controls?: EngineControl[];
    docker?: { image: string; gpu?: boolean } | null;
  } | null;
  defaultContext?: number | null;
  defaultConcurrency?: number | null;
  generationEfforts?: GenerationSettings["reasoningEffort"][] | null;
  kvTypes: string[];
  defaultKvType: string;
  specOptions: string[];
  defaultSpec: string;
}

export interface RuntimeSettings {
  backend: Backend;
  model: string;
  modelId: string;
  context: number;
  concurrency: number;
  kvType: string;
  /** Shared KV capacity in tokens; 0 = auto. */
  kvCapacity?: number;
  /** Startup reservation in tokens across slots, independent of the context limit. */
  kvPool?: number | "full";
  /** NInfer context pool in GiB; 0 selects automatic sizing. */
  contextCapacityGib?: number | null;
  /** Speculative backend: "none" or backend-specific (mtp, dflash, dflash2). */
  spec?: string;
  /** Load Vision resources for NInfer; requires restart. */
  vision?: boolean;
  /** Infernix token embeddings in pinned host RAM; requires restart. */
  embeddingHost?: boolean;
  /** Only explicitly selected optional arguments are added to the launch. */
  generationOverrides?: GenerationToken[];
  /** Explicit values for this engine only. An absent key never emits a flag. */
  controls?: Record<string, EngineControlValue>;
}

export type GenerationToken = `{${keyof GenerationSettings}}`;

export interface GenerationSettings {
  maxTokens: number;
  temperature: number;
  topK: number;
  topP: number;
  minP: number;
  presencePenalty: number;
  frequencyPenalty: number;
  repeatPenalty: number;
  reasoningEffort: "none" | "low" | "medium" | "high" | "xhigh";
}

export interface Preset {
  schemaVersion: 1;
  name: string;
  runtime: RuntimeSettings;
  generation: GenerationSettings;
}

export interface EditorDraft {
  tab: import("./tabs").Tab;
  preset: Preset;
  baseline: Preset | null;
  /** Identifies the running session at the time of the edit. */
  launchId: number | null;
}

export interface RuntimeStatus {
  launchId: number | null;
  phase: "stopped" | "starting" | "ready" | "connected" | "stopping" | "failed";
  backend: Backend | null;
  model: string | null;
  message: string;
  warnings?: string[];
  preset: Preset | null;
  /** When the host last brought the runtime to "ready" (ISO-8601 UTC). */
  startedAt: string | null;
}

export interface BootstrapData {
  /** Definitions managed by the desktop app when it last started. */
  installedEngines?: string[];
  /** Active portable definitions, with paths relative to the executable. */
  engineFiles?: Record<string, string>;
  pendingEngines?: string[];
  lockedKeys?: string[];
  modelDirExists?: boolean;
  engineWarnings: string[];
  enginePaths?: Record<string, { path: string; exists: boolean }>;
  ninferDocker?: { image: string; volume: string; helperImage: string } | null;
  noLogs: boolean;
  piConfigured?: boolean;
  models: Record<Backend, ModelInfo[]>;
  capabilities: Record<Backend, BackendCapability>;
  presets: Preset[];
  status: RuntimeStatus;
  modelDir: string;
}

export interface LaunchPlan {
  program: string;
  args: string[];
  requiresRestart: boolean;
  workingDir?: string | null;
}

export interface EngineImportPreview {
  id: string;
  engine: BackendCapability;
  plan: LaunchPlan;
  warnings: string[];
}

/** Live GPU telemetry (NVML, GPU 0). Null fields when unavailable. */
export interface GpuStats {
  name: string;
  utilization: number | null;
  vramUsedMib: number | null;
  vramTotalMib: number | null;
  temperatureC: number | null;
  powerW: number | null;
}
