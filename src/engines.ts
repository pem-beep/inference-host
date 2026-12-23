import registry from "./engines.json" with { type: "json" };
import type { Backend, BackendCapability } from "./types";

const engines = registry.engines;
const builtins = Object.keys(engines) as (keyof typeof engines)[];

// Preserve the built-in card order, followed by local definitions.
export function engineIds(capabilities: Record<Backend, BackendCapability>) {
  return [...new Set([...builtins, ...Object.keys(capabilities)])]
    .filter((id) => Object.hasOwn(capabilities, id));
}
export function byEngine<T>(value: (id: keyof typeof engines) => T) {
  return Object.fromEntries(
    builtins.map((id) => [id, value(id)]),
  ) as Record<Backend, T>;
}

export function modelFormats(id: Backend, engine: BackendCapability) {
  if (engine.cli) return [`.${engine.cli.extension}`];
  if (id === "Infernix") return [".infernix", ".ninfer"];
  if (id === "NInfer") return [".ninfer"];
  if (id === "Strata") return ["strata-*.json"];
  return [];
}

export const previewCapabilities = engines as Record<Backend, BackendCapability>;
