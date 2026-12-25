import type { RuntimeStatus } from "./types";

export const endpoint = "http://127.0.0.1:8080/v1";

export async function servedModels(): Promise<string[]> {
  const response = await fetch(endpoint + "/models", {
    signal: AbortSignal.timeout(5000), redirect: "error", cache: "no-store",
  });
  if (!response.ok) throw new Error(`GET /v1/models returned HTTP ${response.status}`);
  const rows = (await response.json())?.data;
  if (!Array.isArray(rows) || !rows.length ||
      !rows.every(row => typeof row?.id === "string" && row.id.trim())) {
    throw new Error("No valid model IDs returned by /v1/models");
  }
  return [...new Set<string>(rows.map(row => row.id))];
}

// Only pass public connection fields into recipes. Never pass the whole preset.
export function connection(status: RuntimeStatus, model: string, contextBound: boolean) {
  // Some clients expand environment references or file directives inside strings.
  if (!/^[\p{L}\p{N}][\p{L}\p{N} ._+:/@-]*$/u.test(model) || model.trim() !== model) {
    throw new Error("Use a simple model alias before copying client settings.");
  }
  const preset = contextBound && status.phase === "ready" && status.preset?.runtime.modelId === model
    ? status.preset : null;
  const context = preset?.runtime.context || undefined;
  const output = preset?.generation.maxTokens || undefined;
  return { model, context, output: context && output ? Math.min(context, output) : undefined };
}

type Connection = ReturnType<typeof connection>;
type Recipe = {
  label: string;
  destination: string;
  hint: string;
  placeholderKey?: boolean;
  render: (info: Connection) => string;
};

const json = (value: unknown) => JSON.stringify(value, null, 2);
const provider = "inference-host";
const local = { baseURL: endpoint, apiKey: "local" };

export const recipes: Recipe[] = [
  {
    label: "Any agent",
    destination: "Connection details · JSON",
    hint: "Give these values to your coding agent. Ask it to add a local provider and preserve your existing defaults.",
    render: ({ model, context, output }) => json({
      baseUrl: endpoint, model, contextWindow: context, maxOutputTokens: output,
    }),
  },
  {
    label: "Pi",
    placeholderKey: true,
    destination: "~/.pi/agent/models.json",
    hint: "Merge the provider into models.json. Use /model in Pi and select Inference Host.",
    render: ({ model, context, output }) => json({ providers: { [provider]: {
      baseUrl: endpoint, api: "openai-completions", apiKey: "local",
      models: [{ id: model, name: "Inference Host", contextWindow: context, maxTokens: output }],
    } } }),
  },
  {
    label: "Hermes",
    destination: "~/.hermes/config.yaml",
    hint: "Merge under providers and select the custom provider in Hermes. Requires Chat Completions.",
    render: ({ model, context }) => [
      "providers:", "  inference-host:", "    api: " + endpoint,
      "    transport: chat_completions", "    default_model: " + json(model),
      ...(context ? ["    context_length: " + context] : []),
    ].join("\n"),
  },
  {
    label: "OpenCode v1",
    placeholderKey: true,
    destination: "opencode.json · v1",
    hint: "Merge under provider. Keep existing providers and select Inference Host in the model picker.",
    render: ({ model, context, output }) => json({ provider: { [provider]: {
      name: "Inference Host", npm: "@ai-sdk/openai-compatible", options: local,
      models: { [model]: { name: model, limit: context && output ? { context, output } : undefined } },
    } } }),
  },
  {
    label: "OpenCode v2",
    placeholderKey: true,
    destination: "opencode.jsonc · v2",
    hint: "Merge under providers. Use this format only with OpenCode v2.",
    render: ({ model }) => json({ providers: { [provider]: {
      name: "Inference Host", package: "@opencode/ai/providers/openai-compatible",
      settings: local, models: { [model]: { name: model } },
    } } }),
  },
  {
    label: "Codex CLI",
    destination: "~/.codex/inference-host.config.toml",
    hint: "Codex 0.134+ · Run codex --profile inference-host. Requires streaming Responses and tool support. Check these separately.",
    render: ({ model, context }) => [
      "model = " + json(model), 'model_provider = "inference-host"',
      ...(context ? ["model_context_window = " + context] : []),
      "", "[model_providers.inference-host]", 'name = "Inference Host"',
      "base_url = " + json(endpoint), 'wire_api = "responses"',
    ].join("\n"),
  },
  {
    label: "Continue",
    placeholderKey: true,
    destination: "~/.continue/config.yaml",
    hint: "Add this entry to the existing models list. Keep the file’s name, version and schema.",
    render: ({ model, context, output }) => [
      "models:", "  - name: Inference Host", "    provider: openai",
      "    model: " + json(model), "    apiBase: " + endpoint, "    apiKey: local",
      ...(context && output ? ["    defaultCompletionOptions:", "      contextLength: " + context,
        "      maxTokens: " + output] : []),
    ].join("\n"),
  },
  {
    label: "DeepSeek Harness",
    destination: "cordis.patch.yml · llm-pi-ai",
    hint: "For the local-llm provider only. Merge this fragment into config.providers and preserve the other routes.",
    render: ({ model, context, output }) => [
      "local-llm:", "  baseURL: " + endpoint, "  models:", "    - id: " + json(model),
      "      name: " + json(model),
      ...(context ? ["      contextWindow: " + context] : []),
      ...(output ? ["      maxTokens: " + output] : []),
    ].join("\n"),
  },
];
