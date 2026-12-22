import assert from "node:assert/strict";
import test from "node:test";
import docker from "../examples/engines/docker.json" with { type: "json" };
import example from "../examples/engines/example.json" with { type: "json" };
import { engineIds, previewCapabilities } from "../src/engines.ts";
import {
  defaultRuntime,
  generationEffortsFor,
  resolveEffort,
  settingsForStatus,
  speculationSetting,
} from "../src/runtimeSettings.ts";

for (const { id, engine } of [example, docker]) {
  test(id + " preserves explicit defaults when another engine shares the extension", () => {
    const data = panel();
    data.capabilities[id] = { ...engine, defaultContext: 12345, defaultConcurrency: 5 };
    data.models[id] = [{ id: "test", file: "test.gguf", backend: id }];
    data.models["llama.cpp"] = [{ id: "test", file: "test.gguf", backend: "llama.cpp" }];
    const { runtime } = settingsForStatus(data, { backend: id, model: "test.gguf" });
    assert.equal(runtime.backend, id);
    assert.equal(runtime.context, 12345);
    assert.equal(runtime.concurrency, 5);
    assert.equal(speculationSetting(runtime, engine), "Engine default");
  });
}

test("a new CLI can bind its own speculation modes with no engine-name special case", () => {
  const engine = {
    ...example.engine, specOptions: ["disabled", "custom"], defaultSpec: "custom",
    cli: { ...example.engine.cli, args: ["{model}", "--mode", "{spec}"] },
  };
  const runtime = defaultRuntime({ capabilities: { Custom: engine }, models: { Custom: [] } }, "Custom");
  assert.equal(speculationSetting(runtime, engine), "custom");
  assert.equal(speculationSetting({ ...runtime, spec: "disabled" }, engine), "disabled");
});

function panel() {
  const capabilities = { ...previewCapabilities, [example.id]: example.engine };
  const models = Object.fromEntries(engineIds(capabilities).map((id) => [id, []]));
  models.Example.push({ id: "test", file: "test.gguf", backend: "Example" });
  return { models, capabilities };
}

test("a local engine appears in the picker and restores declared defaults", () => {
  const data = panel();
  assert.equal(engineIds(data.capabilities).at(-1), "Example");
  const r = settingsForStatus(data, {}).runtime;
  assert.equal(r.backend, "Example");
  assert.equal(r.model, "test.gguf");
  assert.equal(r.kvType, "f16");
  assert.equal(r.context, 8192);
  assert.equal(r.concurrency, 1);
  assert.deepEqual(generationEffortsFor(example.engine), ["none"]);
  assert.equal(resolveEffort(generationEffortsFor(example.engine), "xhigh"), "none");
});

test("a known owner wins when two engines share a file and a removed owner is safe", () => {
  const data = panel();
  data.models["llama.cpp"].push({ id: "test", file: "test.gguf", backend: "llama.cpp" });
  const status = { model: "test", backend: "Example" };
  const { runtime } = settingsForStatus(data, status);
  assert.equal(runtime.backend, "Example");
  delete data.models.Example;
  delete data.capabilities.Example;
  const restored = settingsForStatus(data, { ...status, preset: { runtime } });
  assert.equal(restored.runtime.backend, "llama.cpp");
});

test("built-in preset defaults and reasoning effort fallbacks match engine capabilities", () => {
  const data = panel();
  assert.equal(defaultRuntime(data, "NInfer").concurrency, 2);
  assert.equal(defaultRuntime(data, "Strata").context, 32768);
  assert.equal(resolveEffort(generationEffortsFor(data.capabilities.Basalt), "medium"), "high");
  assert.equal(resolveEffort(generationEffortsFor(data.capabilities.Strata), "xhigh"), "high");
  assert.ok(generationEffortsFor(data.capabilities.NInfer).includes("high"));
});
