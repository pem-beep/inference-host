import assert from "node:assert/strict";
import test from "node:test";
import docker from "../examples/engines/docker.json" with { type: "json" };
import example from "../examples/engines/example.json" with { type: "json" };
import { engineIds, previewCapabilities } from "../src/engines.ts";
import {
  defaultRuntime,
  controlActive,
  selectRuntimeModel,
  needsSetup,
  enginePathKey,
  generationEffortsFor,
  generationBinding,
  generationDefaults,
  kvSetting,
  samplingWarnings,
  setEngineControl,
  setOverride,
  resolveEffort,
  settingsForPreset,
  settingsForStatus,
  speculationSetting,
} from "../src/runtimeSettings.ts";

test("the cache summary distinguishes a shared reservation, token capacity and GiB budget", () => {
  const describe = (backend, settings) => kvSetting({ backend, ...settings }, previewCapabilities[backend]);
  assert.equal(describe("Basalt", { kvCapacity: 65536 }).value, "Dynamic");
  assert.equal(describe("Basalt", { kvPool: 20000 }).value, `${(20000).toLocaleString()} reserved`);
  assert.equal(describe("Basalt", { kvPool: "full" }).value, "Full reservation");
  assert.equal(describe("Infernix", { kvCapacity: 131072 }).value, "128K tokens");
  assert.equal(describe("NInfer", {}).value, "6 GiB");
  assert.equal(describe("NInfer", { contextCapacityGib: 0 }).value, "Auto");
  assert.equal(describe("llama.cpp", {}), undefined);
  assert.equal(describe("Strata", {}), undefined);
});

test("generation destinations match the five launch adapters and optional overrides", () => {
  const data = hostData();
  const targets = (backend, fields) => fields.map(key => generationBinding(
    defaultRuntime(data, backend), data.capabilities[backend], key).destination);
  const fields = ["maxTokens", "temperature", "topK", "repeatPenalty", "reasoningEffort"];
  assert.deepEqual(targets("Basalt", fields), ["Client limit", "Saved only", "Saved only", "Saved only", "Saved only"]);
  assert.deepEqual(targets("llama.cpp", fields), ["Server", "Server", "Server", "Server", "Saved only"]);
  assert.deepEqual(targets("Strata", fields), ["Client limit", "Config", "Config", "Config", "Saved only"]);
  for (const id of ["Infernix", "NInfer"]) {
    assert.deepEqual(targets(id, fields), ["Server", "Server", "Server", "Saved only", "Saved only"]);
  }
  const runtime = defaultRuntime(data, "Basalt");
  const cap = data.capabilities.Basalt;
  assert.equal(generationBinding(runtime, cap, "temperature", true).destination, "Pi config");
  const selection = setOverride(runtime, "{temperature}", true);
  assert.equal(generationBinding(selection, cap, "temperature").destination, "Server");
  assert.equal(generationBinding(selection, cap, "topK").enabled, false);
  assert.equal(generationBinding(runtime, cap, "temperature").enabled, false);
  assert.deepEqual(setOverride(selection, "{temperature}", false).generationOverrides, []);
  const restored = settingsForStatus(data, { preset: { runtime: selection, generation: generationDefaults } });
  assert.deepEqual(restored.runtime.generationOverrides, ["{temperature}"]);
  assert.equal(defaultRuntime(data, "llama.cpp").generationOverrides, undefined);
});

test("a conditional control reads only explicit parent selections, including false", () => {
  const control = { when: { control: "toString", equals: false } };
  assert.equal(controlActive(control, {}), false);
  assert.equal(controlActive(control, { controls: { toString: false } }), true);
  assert.equal(controlActive({ when: { control: "mode", notEquals: "slow" } }, {}), true);
});

test("Basalt retains hidden draft settings across saves and reconnects without adding flags to old presets", () => {
  const data = hostData();
  const cap = data.capabilities.Basalt;
  const window = cap.cli.controls.find(c => c.id === "draftWindow");
  const old = defaultRuntime(data, "Basalt");
  assert.equal(old.kvType, "int8");
  assert.equal(old.controls, undefined);
  assert.equal(speculationSetting(old, cap), "Automatic");
  assert.equal(controlActive(window, old), true);
  const tuned = setEngineControl(setEngineControl(old, "draftWindow", 8), "drafter", "mtp");
  const off = setEngineControl(tuned, "drafter", "off");
  const preset = JSON.parse(JSON.stringify({ schemaVersion: 1, name: "Round trip", runtime: off, generation: generationDefaults }));
  const restored = settingsForStatus(data, { preset }).runtime;
  assert.equal(controlActive(window, restored), false);
  assert.equal(speculationSetting(restored, cap), "Off");
  const active = setEngineControl(restored, "drafter", "dflash2");
  assert.equal(controlActive(window, active), true);
  assert.equal(speculationSetting(active, cap), "DFlash2 · window 8");
  assert.deepEqual(settingsForPreset(data, { runtime: old }).controls, undefined);
});

test("a local definition controls its own optional and fixed generation bindings", () => {
  const cap = { ...example.engine, cli: { ...example.engine.cli, args: ["{model}", "--k", "{topK}"],
    optionalArgs: [["--reason", "{reasoningEffort}"]] } };
  const runtime = { backend: "Example" };
  assert.equal(generationBinding(runtime, cap, "topK").destination, "Server");
  assert.equal(generationBinding(runtime, cap, "reasoningEffort").optional, "--reason");
  const selected = setOverride(runtime, "{reasoningEffort}", true);
  assert.equal(generationBinding(selected, cap, "reasoningEffort").enabled, true);
  assert.equal(generationBinding(selected, cap, "topP").destination, "Saved only");
});

test("adapter destinations follow the registry independent of engine names", () => {
  const cap = { adapterArgs: [["--repeat", "{repeatPenalty}"]] };
  const config = { samplingConfig: { topP: "top_p" } };
  const runtime = { backend: "Infernix" };
  assert.equal(generationBinding(runtime, cap, "repeatPenalty").destination, "Server");
  assert.equal(generationBinding(runtime, cap, "temperature").destination, "Saved only");
  assert.equal(generationBinding(runtime, config, "topP").destination, "Config");
  assert.equal(generationBinding(runtime, config, "maxTokens").destination, "Client limit");
});

test("engine control defaults seed new selections without altering existing presets", () => {
  const data = hostData();
  const before = defaultRuntime(data, "Example");
  delete before.controls;
  data.capabilities.Example = { ...example.engine, cli: { ...example.engine.cli, controls: [
    { id: "threads", label: "Threads", type: "integer", flag: "--threads", default: 0 },
    { id: "mode", label: "Mode", type: "choice", flag: "--mode", options: ["a", "b"], default: "b" },
    { id: "cache", label: "Cache", type: "boolean", flag: "--cache", default: false },
    { id: "scale", label: "Scale", type: "number", flag: "--scale" },
  ] } };
  const restore = runtime => settingsForStatus(data, { preset: { runtime, generation: generationDefaults } }).runtime;
  assert.deepEqual(restore(before), before);
  const fresh = defaultRuntime(data, "Example");
  assert.deepEqual(fresh.controls, { threads: 0, mode: "b", cache: false });
  assert.equal(defaultRuntime(data, "llama.cpp").controls, undefined);
  const edited = setEngineControl(setEngineControl(before, "scale", 0.5), "mode", "a");
  assert.deepEqual(restore(edited).controls, { scale: 0.5, mode: "a" });
  const reset = setEngineControl(edited, "mode");
  assert.deepEqual(reset.controls, { scale: 0.5 });
  assert.deepEqual(setEngineControl(reset, "scale"), before);
  assert.deepEqual(edited.controls, { scale: 0.5, mode: "a" });
  assert.ok(!Object.hasOwn(before, "controls"));
});

test("warnings describe the reference build without clamping loaded presets", () => {
  const at = (backend, topK) => samplingWarnings({ backend }, { ...generationDefaults, topK });
  assert.deepEqual(at("NInfer", 20), []);
  assert.match(at("NInfer", 21)[0], /20/);
  assert.match(at("Infernix", 64)[0], /Muse/);
  assert.deepEqual(at("llama.cpp", 64), []);
  assert.deepEqual(at("Strata", 64), []);
  const invalid = Object.freeze({ ...generationDefaults, topK: 0, topP: 0, frequencyPenalty: -1 });
  assert.equal(samplingWarnings({ backend: "Strata" }, invalid).length, 3);
  assert.deepEqual(samplingWarnings({ backend: "Basalt" }, invalid), []);
  assert.match(samplingWarnings({ backend: "Basalt", generationOverrides: ["{topP}"] }, invalid)[0], /Top P/);
});

test("Glimmer without a requested drafter leaves the engine default", () => {
  const runtime = { backend: "llama.cpp", spec: "none" };
  const glimmer = { acceleration: "DFlash2", runtimeDefaults: runtime };
  assert.equal(speculationSetting(runtime, previewCapabilities["llama.cpp"], glimmer), "Engine default");
});

test("first-run setup is limited to unconfigured desktop sessions", () => {
  const fresh = { ...hostData(), enginePaths: {}, status: { phase: "stopped" }, presets: [] };
  assert.equal(needsSetup(fresh), true);
  for (const overrides of [
    { enginePaths: undefined },
    { enginePaths: { LLAMA_SERVER: { exists: false } } },
    { presets: [{}] },
    { status: { phase: "connected" } },
    { lockedKeys: ["INFERENCE_HOST_SETTINGS"] },
    { ninferDocker: { image: "local/test" } },
  ]) assert.equal(needsSetup({ ...fresh, ...overrides }), false);
});

test("loading and reconnecting apply the same legacy defaults without changing a preset", () => {
  const data = hostData();
  const legacy = Object.freeze({ backend: "Example", model: "test.gguf", modelId: "test" });
  const runtime = Object.freeze({ ...legacy, kvCapacity: 8192, spec: "none", controls: { threads: 4 } });
  for (const saved of [legacy, runtime]) {
    const preset = { schemaVersion: 1, name: "Existing", runtime: saved, generation: generationDefaults };
    const loaded = settingsForPreset(data, preset);
    assert.deepEqual(loaded, settingsForStatus(data, { phase: "ready", preset }).runtime);
    assert.deepEqual(loaded, saved === legacy ? { ...legacy, kvCapacity: 0, spec: data.capabilities.Example.defaultSpec } : runtime);
  }
});

test("tray restore keeps edits only for available models and the same active runtime", () => {
  const data = hostData();
  const runtime = defaultRuntime(data, "Example");
  const preset = { schemaVersion: 1, name: "Launched", generation: generationDefaults, runtime };
  const edited = {
    ...preset, name: "Next run",
    generation: { ...generationDefaults, temperature: 0.35 },
    runtime: { ...runtime, controls: { threads: 8 } },
  };
  const editor = { preset: edited, launchId: 3 };
  const stopped = { phase: "stopped" };
  const running = { phase: "ready", launchId: 3, preset };
  const restore = (status, draft = editor) => settingsForStatus(data, status, draft);
  assert.equal(restore(stopped, null).name, undefined);
  assert.deepEqual(restore(stopped), edited);
  assert.deepEqual(restore(running), edited);
  assert.equal(restore({ ...running, launchId: 4 }).name, "Launched");
  assert.equal(restore({ ...running, phase: "starting", launchId: 4 }).name, "Launched");
  assert.equal(restore({ phase: "connected", model: "test" }).name, undefined);
  const other = { ...preset, runtime: { ...runtime, model: "other.gguf" } };
  data.models.Example.push({ file: "other.gguf", id: "other", backend: "Example" });
  assert.deepEqual(restore({ ...running, preset: other }), edited);
  assert.equal(restore({ ...running, preset: other, launchId: 4 }).runtime.model, "other.gguf");
  assert.equal(running.preset.name, "Launched");
  data.models.Example = [];
  assert.equal(restore(stopped).name, undefined);
  delete data.capabilities.Example;
  assert.notEqual(restore(stopped).runtime.backend, "Example");
});

test("mixed libraries prefer a server configured on this machine", () => {
  const data = hostData();
  data.enginePaths = { EXAMPLE_SERVER: { exists: true } };
  data.models["llama.cpp"].push({ file: "other.gguf", id: "other", backend: "llama.cpp" });
  assert.equal(settingsForStatus(data, {}).runtime.backend, "Example");
  data.enginePaths.LLAMA_SERVER = { exists: true };
  assert.equal(settingsForStatus(data, {}).runtime.backend, "llama.cpp");
  data.models["llama.cpp"].unshift({ file: "fast.gguf", id: "fast", backend: "llama.cpp", acceleration: "FastMTP" });
  assert.equal(settingsForStatus(data, {}).runtime.model, "other.gguf");
  assert.equal(enginePathKey("Strata", {}), "STRATA_DIR");
  assert.equal(enginePathKey("Infernix", {}), "INFERNIX_SERVER");
  assert.equal(enginePathKey(docker.id, docker.engine), undefined);
});

for (const { id, engine } of [example, docker]) {
  test(id + " preserves explicit defaults when another engine shares the extension", () => {
    const data = hostData();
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

function hostData() {
  const capabilities = { ...previewCapabilities, [example.id]: example.engine };
  const models = Object.fromEntries(engineIds(capabilities).map((id) => [id, []]));
  models.Example.push({ id: "test", file: "test.gguf", backend: "Example" });
  return { models, capabilities };
}

test("model changes preserve same-engine edits and only apply a profile on a new selection or explicit reset", () => {
  const data = hostData();
  const backend = "llama.cpp";
  const current = { ...defaultRuntime(data, backend), model: "a.gguf", modelId: "saved",
    spec: "fastMtp", vision: true, context: 8192, controls: { threads: 4 }, generationOverrides: ["{topP}"] };
  const select = (file, reapply) => selectRuntimeModel(data, current, backend, file, reapply);
  data.models[backend] = [
    { file: "a.gguf", id: "new" }, { file: "b.gguf", id: "b" },
    { file: "c.gguf", id: "c", runtimeDefaults: { ...defaultRuntime(data, backend), context: 4096 } },
  ];
  assert.equal(select("a.gguf"), current);
  assert.equal(select("a.gguf", true).modelId, "new");
  assert.equal(select("missing.gguf"), current);
  assert.deepEqual(select("b.gguf"), { ...current, model: "b.gguf", modelId: "b", vision: false, spec: "none", kvPool: undefined });
  assert.equal(select("c.gguf").context, 4096);
  assert.deepEqual(select("c.gguf").controls, current.controls);
  assert.deepEqual(select("c.gguf").generationOverrides, current.generationOverrides);
  assert.deepEqual(selectRuntimeModel(data, current, "Example", "test.gguf"), defaultRuntime(data, "Example"));
});

test("a local engine appears in the picker and restores declared defaults", () => {
  const data = hostData();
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
  const data = hostData();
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
  const data = hostData();
  assert.equal(defaultRuntime(data, "NInfer").concurrency, 2);
  assert.equal(defaultRuntime(data, "Strata").context, 32768);
  assert.equal(resolveEffort(generationEffortsFor(data.capabilities.Basalt), "medium"), "high");
  assert.equal(resolveEffort(generationEffortsFor(data.capabilities.Strata), "xhigh"), "high");
  assert.ok(generationEffortsFor(data.capabilities.NInfer).includes("high"));
});
