import assert from "node:assert/strict";
import test from "node:test";
import { createServer } from "vite";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { displayCommand } from "../src/commandDisplay.ts";

test("launch previews preserve argument boundaries and escape hidden direction changes", () => {
  const plan = { program: "server bin", args: ["--model", "file a", "", "x\ny", "a\u202eb"] };
  assert.equal(displayCommand(plan), '"server bin" --model "file a" "" "x\\ny" "a\\u202eb"');
});

function workspaceServer() {
  return createServer({
    configFile: false,
    optimizeDeps: { noDiscovery: true, include: [] },
    server: { middlewareMode: true, hmr: false, ws: false, watch: null },
    appType: "custom",
  });
}

test("custom controls are reviewable at import and editable in Runtime without backfilling old presets", async () => {
  const server = await workspaceServer();
  try {
    const { ImportReview } = await server.ssrLoadModule("/src/EngineImport.tsx");
    const { EnginePanel } = await server.ssrLoadModule("/src/panels/EnginePanel.tsx");
    const { defaultRuntime } = await server.ssrLoadModule("/src/runtimeSettings.ts");
    const { default: example } = await server.ssrLoadModule("/examples/engines/example.json");
    const controls = [
      { id: "threads", label: "Threads", type: "integer", flag: "--threads", min: 0, max: 96, default: 0 },
      { id: "scale", label: "Scale", type: "number", flag: "--scale", min: 0.5 },
      { id: "mode", label: "Mode", type: "choice", flag: "--mode", options: ["fast", "full", "off"], omit: "off" },
      { id: "rows", label: "Rows", type: "integer", flag: "--rows", min: 2,
        when: { control: "mode", notEquals: "off" }, inactiveValue: 0 },
      { id: "cache", label: "Cache", type: "boolean", flag: "--cache", default: true },
    ];
    const engine = { ...example.engine, cli: { ...example.engine.cli, controls } };
    const preview = { id: "Example", engine, plan: { program: "server", args: ["--threads", "0", "--cache"] }, warnings: [] };
    const review = renderToStaticMarkup(createElement(ImportReview, { preview }));
    assert.match(review, /Optional arguments.*--threads.*integer, min 0, max 96.*--scale.*number, min 0.5/s);
    assert.match(review, /--mode.*fast \| full.*--cache.*switch/s);
    assert.match(review, /omit flag for off.*--rows.*when mode ≠ off.*otherwise 0/s);
    const data = { capabilities: { Example: engine }, models: { Example: [] }, engineWarnings: [] };
    const { default: Inventory } = await server.ssrLoadModule("/src/Inventory.tsx");
    const inventory = renderToStaticMarkup(createElement(Inventory, { data, tab: "engines", status: { phase: "stopped" } }));
    assert.match(inventory, /Threads.*--threads.*Cache.*--cache/s);
    const runtime = defaultRuntime(data, "Example");
    const edit = controls => renderToStaticMarkup(createElement(EnginePanel, {
      data, runtime: { ...runtime, controls }, dockerNames: null,
    }));
    const fresh = edit(runtime.controls);
    assert.match(fresh, /id="engine-control-threads"[^>]*step="1"[^>]*min="0" max="96"[^>]*value="0"/);
    assert.match(fresh, /value="send" selected="">Send flag/);
    const old = edit(undefined);
    assert.doesNotMatch(old, /value="send" selected=""/);
    assert.match(old, /id="engine-control-threads"[^>]*value=""/);
    assert.match(old, /id="engine-control-rows"/);
    assert.doesNotMatch(edit({ mode: "off", rows: 8 }), /id="engine-control-rows"/);
    assert.match(edit({ mode: "fast", rows: 8 }), /id="engine-control-rows"[^>]*value="8"/);
    const edited = edit({ scale: 1.25, mode: "full", cache: false });
    assert.match(edited, /id="engine-control-scale"[^>]*step="any"[^>]*value="1.25"/);
    assert.match(edited, /value="full" selected="">full.*selected="">Omit flag/s);
    assert.match(edited, /aria-label="Reset Scale"/);
    assert.match(edit({ mode: "obsolete", legacy: 0 }), /obsolete.*no longer supported.*Remove legacy/s);
    assert.match(edit({ threads: 97 }), /97.*no longer supported/);
    const outdated = Object.freeze({ ...runtime, kvPool: 4096, kvType: "old-kv", spec: "old-spec" });
    const repair = renderToStaticMarkup(createElement(EnginePanel, {
      data, runtime: outdated, dockerNames: null,
    }));
    assert.match(repair, /old-kv · Unsupported/);
    assert.match(repair, /Remove reservation/);
    assert.match(repair, /old-spec · Unsupported/);
    assert.doesNotMatch(fresh, /Unsupported|Remove reservation/);
  } finally {
    await server.close();
  }
});

test("fixed CLI arguments do not expose placeholder limits and host warnings survive No logs", async () => {
  const server = await workspaceServer();
  try {
    const { EnginePanel } = await server.ssrLoadModule("/src/panels/EnginePanel.tsx");
    const { RuntimePanel } = await server.ssrLoadModule("/src/panels/RuntimePanel.tsx");
    const { PresetsPanel } = await server.ssrLoadModule("/src/panels/PresetsPanel.tsx");
    const { defaultRuntime, generationDefaults, runtimeBindings } = await server.ssrLoadModule("/src/runtimeSettings.ts");
    const { default: example } = await server.ssrLoadModule("/examples/engines/example.json");
    const cli = { ...example.engine.cli, args: ["-m", "{model}", "--ctx-size", "4096"] };
    const cap = { ...example.engine, cli, defaultContext: undefined };
    const data = { capabilities: { Example: cap }, models: { Example: [{ file: "test.gguf", id: "test" }] } };
    const runtime = defaultRuntime(data, "Example");
    const preset = { runtime, generation: generationDefaults, name: "Saved" };
    const render = (view, props) => renderToStaticMarkup(createElement(view, { data, runtime, ...props }));
    assert.equal(runtime.context, 65536);
    assert.equal(runtimeBindings(cap).context, false);
    assert.equal(runtimeBindings({ cli: { args: ["{totalContext}"] } }).multiplier, true);
    assert.equal(runtimeBindings({ cli: { args: ["{totalContext}"] } }).context, false);
    assert.equal(runtimeBindings({ cli: { args: ["{totalContext}", "{concurrency}"] } }).context, true);
    assert.doesNotMatch(render(EnginePanel, {}), /Context per session|Concurrent slots|KV cache precision/);
    const pool = render(EnginePanel, { data: { ...data, capabilities: { Example: {
      ...cap, cli: { ...cli, kvPoolFlag: "--pool" },
    } } }, runtime: { ...runtime, kvPool: 81920 } });
    assert.match(pool, /Reserve all<.*Engine limit/s);
    assert.doesNotMatch(pool, /65.536 tokens|Up to|Enter 1 to/);
    const panel = render(RuntimePanel, {
      ...data, status: { phase: "ready", warnings: ["Could not update Pi"], preset },
      actions: { noLogs: true, check: {} }, logs: ["PRIVATE LOG"],
    });
    assert.match(panel, /Context.*Engine managed.*KV cache.*Engine managed.*Could not update Pi/s);
    assert.doesNotMatch(panel, /PRIVATE LOG|65.536 tokens/);
    const saved = { ...preset, name: runtime.model };
    const list = (presetName, baseline = null) => render(PresetsPanel, { presets: [saved], baseline, generation: generationDefaults, backends: ["Example"], presetName });
    assert.doesNotMatch(list(""), /64K context|F16|16K output/);
    assert.match(list(""), /disabled="">Save current.*already uses this name/s);
    assert.match(list(runtime.model), /disabled="">Save current.*already uses this name/s);
    assert.match(list(runtime.model, saved), /class="primary">Update/);
  } finally {
    await server.close();
  }
});

test("engine imports show launch arguments before trust and only managed definitions can be removed", async () => {
  const server = await workspaceServer();
  try {
    const { ManageEngines, EnginePicker } = await server.ssrLoadModule("/src/ManageEngines.tsx");
    const { EngineImport, ImportReview } = await server.ssrLoadModule("/src/EngineImport.tsx");
    const { default: native } = await server.ssrLoadModule("/examples/engines/example.json");
    const { default: docker } = await server.ssrLoadModule("/examples/engines/docker.json");
    const all = {
      installedEngines: [native.id],
      capabilities: { Builtin: { summary: "Native" }, [native.id]: native.engine, Manual: docker.engine },
    };
    const props = { all, visible: all, installed: all.installedEngines, canConfigure: true };
    const render = (Component, extra) => renderToStaticMarkup(createElement(Component, { ...props, ...extra }));
    assert.match(render(ManageEngines), /Manage engines.*Add engine/s);
    assert.doesNotMatch(render(ManageEngines, { installed: undefined }), /Add engine/);
    assert.doesNotMatch(render(ManageEngines), /Restart to apply/);
    assert.match(render(ManageEngines, { installed: [] }), /Restart to apply/);
    assert.match(render(ManageEngines, { canConfigure: false }), /disabled=.*Stop the runtime to add/);
    const entries = render(EnginePicker);
    assert.match(entries, /Remove Example definition/);
    assert.doesNotMatch(entries, /Remove (Builtin|Manual) definition/);
    assert.match(render(EnginePicker, { canConfigure: false }), /disabled="" aria-label="Remove Example definition"/);
    const changed = render(EnginePicker, { installed: ["NewEngine"] });
    assert.match(changed, /Example.*Removed · restart to unload.*NewEngine.*Added · restart to load/s);
    assert.doesNotMatch(changed, /Remove Example definition/);

    const empty = render(EngineImport);
    assert.match(empty, /accept="\.json".*Choose JSON file/s);
    assert.doesNotMatch(empty, /Trust and add/);
    const plan = { program: "server", args: ["--model", "test model.gguf", "<script>", "abc\u202edef"], workingDir: "bin" };
    const review = render(ImportReview, { preview: {
      ...native, engine: { ...native.engine, cli: { ...native.engine.cli, kvPoolFlag: "--pool" } },
      plan, warnings: ["Shared executable"],
    } });
    assert.match(review, /EXAMPLE_SERVER.*Sample launch.*--model &quot;test model.gguf&quot;.*Working directory/s);
    assert.match(review, /--temp \{temperature\}.*--pool.*role="alert">Shared executable/s);
    assert.match(review, /abc\\u202edef/);
    assert.doesNotMatch(review, /<script>/);
    const container = render(ImportReview, { preview: { ...docker, plan, warnings: [] } });
    assert.ok(container.includes(docker.engine.cli.docker.image));
    assert.match(container, /GPU access/);
    assert.doesNotMatch(container, /EXAMPLE_SERVER/);
  } finally {
    await server.close();
  }
});

test("first-run setup guides local paths without masking locked or existing settings", async () => {
  const server = await workspaceServer();
  try {
    const { Setup, changedPaths } = await server.ssrLoadModule("/src/Setup.tsx");
    const { EnginePanel } = await server.ssrLoadModule("/src/panels/EnginePanel.tsx");
    const { previewCapabilities } = await server.ssrLoadModule("/src/engines.ts");
    const { defaultRuntime } = await server.ssrLoadModule("/src/runtimeSettings.ts");
    const { default: docker } = await server.ssrLoadModule("/examples/engines/docker.json");
    const { default: custom } = await server.ssrLoadModule("/examples/engines/example.json");
    const capabilities = {
      ...previewCapabilities, [docker.id]: docker.engine,
      [custom.id]: { ...custom.engine, cli: { ...custom.engine.cli, extension: "weights" } },
    };
    const fresh = {
      modelDir: "unused-default", modelDirExists: false, enginePaths: {}, presets: [],
      capabilities, status: { phase: "stopped" }, engineWarnings: [],
      models: Object.fromEntries(Object.keys(capabilities).map(id => [id, []])),
    };
    const setup = (initialBackend, overrides = {}) => renderToStaticMarkup(createElement(Setup, {
      data: { ...fresh, ...overrides }, initialBackend,
    }));
    const first = setup();
    const edited = changedPaths({ ...fresh, lockedKeys: ["FAST_MTP_SERVER"] }, {
      INFERENCE_HOST_MODEL_DIR: "models", LLAMA_SERVER: "llama", FAST_MTP_SERVER: "locked", BASALT_SERVER: "basalt",
    });
    assert.deepEqual(edited.map(f => f.env).sort(), ["BASALT_SERVER", "INFERENCE_HOST_MODEL_DIR", "LLAMA_SERVER"]);
    assert.match(first, /ggml-org\/llama.cpp\/releases.*\.gguf.*Top level only.*llama-server.exe or llama-server/s);
    assert.doesNotMatch(first, /Path not found|unused-default/);
    assert.match(setup("Infernix"), /\.infernix or \.ninfer/);
    assert.match(setup("Basalt"), /\.basalt · Top level only/);
    assert.doesNotMatch(setup("Basalt"), /llama-server|releases/);
    assert.doesNotMatch(setup(docker.id), /Server executable|separate downloads/);
    assert.match(setup(custom.id), /\.weights · Top level only.*Server executable/s);
    assert.match(setup("llama.cpp", { lockedKeys: ["INFERENCE_HOST_MODEL_DIR"] }), /Path not found.*INFERENCE_HOST_MODEL_DIR.*readOnly.*unused-default/s);
    const configured = setup("llama.cpp", { enginePaths: { LLAMA_SERVER: { path: "server", exists: true } } });
    assert.match(configured, /Path not found.*unused-default.*server/s);
    assert.doesNotMatch(configured, /Copy llama.cpp|Set up later/);
    const empty = id => renderToStaticMarkup(createElement(EnginePanel, {
      data: fresh, runtime: defaultRuntime(fresh, id), dockerNames: null,
    }));
    assert.match(empty("Infernix"), /\.infernix or \.ninfer.*Models → Rescan files/s);
    assert.match(empty("Strata"), /strata-\*\.json/);
    assert.doesNotMatch(empty("Strata"), /unused-default/);
  } finally {
    await server.close();
  }
});

test("Engines identifies the active definition for each desktop engine", async () => {
  const server = await workspaceServer();
  try {
    const { default: Inventory } = await server.ssrLoadModule("/src/Inventory.tsx");
    const { previewCapabilities } = await server.ssrLoadModule("/src/engines.ts");
    const { default: example } = await server.ssrLoadModule("/examples/engines/example.json");
    const view = (id, engineFiles, installedEngines = []) => renderToStaticMarkup(createElement(Inventory, {
      tab: "engines", status: { phase: "stopped" },
      data: { capabilities: { [id]: previewCapabilities[id] ?? example.engine }, models: { [id]: [] },
        engineWarnings: [], engineFiles, installedEngines },
    }));
    assert.match(view("Basalt", { Basalt: "engines/basalt.json" }), /Definition<\/dt><dd><code>engines\/basalt\.json/);
    assert.match(view("Basalt", {}), /Definition<\/dt><dd>Built-in fallback/);
    assert.match(view("Example", {}, ["Example"]), /Definition<\/dt><dd>Imported/);
    assert.match(view("Example", {}), /Definition<\/dt><dd>Custom/);
    assert.doesNotMatch(view("Basalt"), /<dt>Definition<\/dt>/);
  } finally {
    await server.close();
  }
});

test("production workspace exposes hosting and storage controls", async () => {
  const server = await workspaceServer();
  try {
    const { TabBar } = await server.ssrLoadModule("/src/TabBar.tsx");
    const { default: Inventory } = await server.ssrLoadModule("/src/Inventory.tsx");
    const { loadBootstrap } = await server.ssrLoadModule("/src/api.ts");
    const nav = renderToStaticMarkup(createElement(TabBar, { tab: "runtime" }));
    assert.match(nav, /Runtime.*Engines.*Models.*Monitor.*Help/);
    assert.doesNotMatch(nav, /Chat|Benchmark|Search|History/);
    globalThis.window = {};
    const data = await loadBootstrap();
    const { initialHidden, visibleData } = await server.ssrLoadModule("/src/ManageEngines.tsx");
    const { settingsForStatus } = await server.ssrLoadModule("/src/runtimeSettings.ts");
    const fresh = visibleData(data, initialHidden(data));
    assert.equal(fresh.models.NInfer, undefined);
    assert.equal(fresh.capabilities.NInfer, undefined);
    assert.ok(fresh.models.Infernix.length); // A shared extension does not require Docker.
    const existing = { ...data, presets: [{ runtime: { backend: "NInfer" } }] };
    assert.ok(visibleData(existing, initialHidden(existing)).models.NInfer);
    assert.ok(visibleData(data, ["NInfer"], "NInfer").capabilities.NInfer);
    const onlyBasalt = visibleData(data, Object.keys(data.models).filter(name => name !== "Basalt"));
    assert.equal(settingsForStatus(onlyBasalt, data.status).runtime.backend, "Basalt");
    assert.ok(data.capabilities.NInfer);
    const { Track } = await server.ssrLoadModule("/src/Track.tsx");
    const renderMonitor = (backend, capabilities, noLogs = true) => renderToStaticMarkup(createElement(Track, {
      capabilities,
      status: { ...data.status, phase: "ready", backend },
      noLogs, logs: ["private test line"],
    }));
    const monitor = renderMonitor("Basalt", data.capabilities);
    const { draftSummary } = await server.ssrLoadModule("/src/Performance.tsx");
    assert.match(monitor, /Drafts accepted/);
    assert.match(draftSummary(25179, 17659), /^70\.1%/);
    assert.match(draftSummary(5369, 3138), /^58.4%/);
    assert.equal(draftSummary(0, 0), "No proposals yet");
    assert.equal(draftSummary(null, null), "Unavailable");
    assert.match(draftSummary(10, 0), /^0.0%/);
    const { EnginePanel } = await server.ssrLoadModule("/src/panels/EnginePanel.tsx");
    const { Setup } = await server.ssrLoadModule("/src/Setup.tsx");
    const setup = (initialBackend, lockedKeys = []) => renderToStaticMarkup(createElement(Setup, {
      data: { ...data, lockedKeys }, initialBackend,
    }));
    assert.match(setup("llama.cpp"), /Model folder.*Server executable.*FastMTP executable/s);
    assert.match(setup("Basalt", ["BASALT_SERVER"]), /Set by .*BASALT_SERVER.*readOnly/s);
    assert.doesNotMatch(setup("Strata"), /Server executable|Model folder/);
    assert.match(setup("NInfer"), /ninfer_helper_image/);
    const { defaultRuntime } = await server.ssrLoadModule("/src/runtimeSettings.ts");
    const pack = { file: "pack.basalt", id: "pack", backend: "Basalt", acceleration: "DFlash2 + MTP", canSelectDrafter: true };
    const local = { ...data, models: { ...data.models, Basalt: [pack] } };
    const engine = renderToStaticMarkup(createElement(EnginePanel, {
      data: local, runtime: defaultRuntime(local, "Basalt"), dockerNames: null,
    }));
    assert.match(engine, /Speculative decoding.*Automatic.*DFlash2 \+ MTP/s);
    assert.match(engine, /KV cache precision.*value="int8" selected="">INT8.*FP16.*NVFP4/s);
    assert.match(engine, /Vision.*Engine default \(Off\).*Dynamic.*CPU/s);
    assert.match(engine, /Draft window.*min="2".*max="32".*Reasoning budget/s);
    assert.doesNotMatch(engine, /spec-readout/);
    assert.match(engine, /KV reservation.*Dynamic.*Reserve tokens.*Reserve all/s);
    assert.doesNotMatch(engine, /Reserved tokens|auto \/ maximize/);
    const edit = (backend, settings) => renderToStaticMarkup(createElement(EnginePanel, {
      data: local, runtime: { ...defaultRuntime(local, backend), ...settings }, dockerNames: null,
    }));
    const selected = { drafter: "dflash2", draftWindow: 8, vision: "cpu", reasoningBudget: 0 };
    const tuned = edit("Basalt", { kvType: "nvfp4", controls: selected });
    assert.match(tuned, /value="nvfp4" selected="">NVFP4.*value="dflash2" selected="">DFlash2.*value="8".*value="cpu" selected="">CPU.*value="0"/s);
    const off = edit("Basalt", { controls: { ...selected, drafter: "off" } });
    assert.doesNotMatch(off, /Draft window|engine-control-draftWindow/);
    const unavailable = edit("Basalt", { model: "unverified.basalt", controls: selected });
    assert.match(unavailable, /Choose Automatic or Off/);
    assert.match(unavailable, /value="mtp" disabled/);
    const reserved = edit("Basalt", { context: 65536, concurrency: 2, kvPool: 12345 });
    assert.match(reserved, /Reserved tokens.*type="number"[^>]*max="131072"[^>]*value="12345"/s);
    assert.match(edit("Basalt", { kvPool: "full" }), /value="full" selected=""/);
    assert.match(edit("Infernix", { kvCapacity: 90000 }), /KV capacity.*type="number"[^>]*value="90000"/s);
    assert.match(edit("NInfer", { contextCapacityGib: 11 }), /Context pool.*type="number"[^>]*value="11"/s);
    assert.doesNotMatch(edit("llama.cpp", {}), /KV capacity|KV reservation/);
    const profiled = (details, saved = {}) => {
      const base = { backend: "llama.cpp", file: "bundle/model.gguf", id: "demo", label: "Example" };
      const model = { ...base, ...details };
      const models = { ...local.models, "llama.cpp": [model] };
      const runtime = { ...defaultRuntime(local, "llama.cpp", base), ...saved };
      return renderToStaticMarkup(createElement(EnginePanel, { data: { ...local, models }, runtime, dockerNames: null }));
    };
    assert.doesNotMatch(profiled({}), />Vision<|DFlash2/);
    assert.match(profiled({ projectorPresent: true }), /On \/ use projector/);
    assert.doesNotMatch(profiled({ projectorPresent: true }), /DFlash2/);
    assert.match(profiled({ projectorPresent: false }, { vision: true }), /disabled=""[^>]*>On \/ use projector.*Projector unavailable/s);
    assert.match(profiled({ draftPresent: true, acceleration: "DFlash2" }), /Engine default.*DFlash2 \(K=7\)/s);
    assert.match(profiled({ draftPresent: false }, { spec: "dflash2" }), /Engine default.*DFlash2 draft missing/s);
    assert.match(profiled({ acceleration: "FastMTP", draftPresent: false }), /FastMTP draft required/);
    assert.match(profiled({ runtimeDefaults: { spec: "fastMtp" } }), /FastMTP profile changed.*Apply current model defaults/s);
    assert.match(profiled({}, { spec: "fastMtp" }), /FastMTP profile changed/);
    assert.match(profiled({}, { modelId: "original" }), /Saved model ID · original/);
    assert.doesNotMatch(edit("Strata", {}), /KV capacity|KV reservation/);
    assert.doesNotMatch(engine, />OFF</);
    assert.doesNotMatch(engine, /Qwen4-35B-A3B/);
    const { GenerationPanel } = await server.ssrLoadModule("/src/panels/GenerationPanel.tsx");
    const { generationDefaults } = await server.ssrLoadModule("/src/runtimeSettings.ts");
    const generation = (backend, generationOverrides) => renderToStaticMarkup(createElement(GenerationPanel, {
      runtime: { backend, generationOverrides }, generation: generationDefaults, capability: data.capabilities[backend],
    }));
    const old = generation("Basalt");
    assert.match(old, /Client limit/);
    assert.match(old, /<details class="panel generation-defaults"><summary>.*16K output/s);
    assert.match(old, /Add setting.*Temperature · 0.7.*Reasoning effort/s);
    assert.doesNotMatch(old, /type="checkbox"|id="generation-temperature"|Engine default/);
    const explicit = generation("Basalt", ["{temperature}"]);
    assert.match(explicit, /aria-label="Remove Temperature override"/);
    assert.doesNotMatch(explicit, /option value="temperature"|id="generation-topP"/);
    assert.match(explicit, /id="generation-temperature"[^>]*value="0.7"/);
    assert.match(generation("Strata"), /id="generation-temperature"[^>]*value="0.7"/);
    assert.doesNotMatch(generation("Infernix"), /generation-repeatPenalty|generation-reasoningEffort/);
    assert.doesNotMatch(generation("NInfer"), /type="checkbox"|Engine default|Add setting/);
    const { speculationSetting } = await server.ssrLoadModule("/src/runtimeSettings.ts");
    assert.equal(speculationSetting({ backend: "Infernix", spec: "none" }, data.capabilities.Infernix), "OFF");
    assert.equal(speculationSetting({ backend: "NInfer", spec: "none" }, data.capabilities.NInfer), "Engine default");
    const { default: example } = await server.ssrLoadModule("/examples/engines/example.json");
    for (const noLogs of [true, false]) {
      for (const id of ["llama.cpp", "Basalt", example.id]) {
        const view = renderMonitor(id, { ...data.capabilities, [example.id]: example.engine }, noLogs);
        assert.match(view, /Numeric metrics.*Avg decode/s);
        assert.equal(view.includes("Event log"), !noLogs);
      }
    }
    assert.match(renderMonitor("NInfer", data.capabilities, false), /Engine logs.*unknown/s);
    assert.doesNotMatch(renderMonitor("Basalt", { Basalt: {} }), /Avg decode/);
    assert.match(monitor, /Avg decode.*Prefill.*Avg first token/s);
    assert.doesNotMatch(monitor, /Event log|private test line|No logs/);
    const view = (tab) => renderToStaticMarkup(createElement(Inventory, { data, tab, status: data.status }));
    const engines = view("engines");
    assert.match(engines, /Docker setup required.*ninfer_image.*ninfer_volume.*ninfer_helper_image/s);
    assert.doesNotMatch(engines, /Manage Docker storage|INFERNIX_SERVER/);
    const configured = renderToStaticMarkup(createElement(Inventory, {
      tab: "engines", status: data.status,
      data: { ...data, ninferDocker: { image: "team/server:v2", volume: "weights_2", helperImage: "tools:python" } },
    }));
    assert.match(configured, /team\/server:v2.*weights_2.*tools:python.*Manage Docker storage/s);
    assert.doesNotMatch(engines, /Docker Models/);
    const native = renderToStaticMarkup(createElement(Inventory, {
      tab: "engines", data, status: data.status, current: { backend: "Basalt" },
    }));
    assert.match(native, /BASALT_SERVER/);
    assert.doesNotMatch(native, /Manage Docker storage|Docker Models/);
    assert.equal(native.split("Configure in Runtime").length, 2);
    const models = view("models");
    assert.equal(models.split("qwen3_8_27b.ninfer").length, 2);
    assert.doesNotMatch(models, /NInfer volume|Manage Docker storage|Docker Models/);
    assert.match(models, /Rescan files/);
    assert.match(native, /Inference Host controls/);
    assert.match(native, /Reference build .*Basalt 0\.11\.0/);
    assert.match(native, /Optional arguments.*Generation defaults.*--repetition-penalty.*--reasoning-effort/s);
    assert.doesNotMatch(native, /defaults to DFlash2/);
    const missing = renderToStaticMarkup(createElement(Inventory, {
      tab: "engines", data: { ...data, enginePaths: { INFERNIX_SERVER: { path: "missing.exe", exists: false } } },
      status: data.status, current: { backend: "Infernix" },
    }));
    assert.match(missing, /Configured path missing/);
    assert.match(missing, /VQ2 is absent/);
    const legacy = renderToStaticMarkup(createElement(EnginePanel, {
      data, runtime: { ...defaultRuntime(data, "Infernix"), kvType: "vq2" }, dockerNames: null,
    }));
    assert.match(legacy, /VQ2 is absent/);
    assert.doesNotMatch(native, /Model defaults|Engine defaults|Context per session|Slots/);
    const { engineCapabilities } = await server.ssrLoadModule("/src/Inventory.tsx");
    const basalt = engineCapabilities("Basalt", data.capabilities.Basalt, pack);
    assert.equal(basalt.evidence, "DFlash2 + MTP in pack");
    assert.deepEqual(basalt.kv, ["INT8", "FP16", "NVFP4"]);
    assert.deepEqual(basalt.methods, ["DFlash2", "MTP"]);
    assert.deepEqual(engineCapabilities("Basalt", data.capabilities.Basalt, { ...pack, canSelectDrafter: false }).methods, []);
    const llama = data.capabilities["llama.cpp"];
    const glimmer = { acceleration: "DFlash2", runtimeDefaults: { context: 131072 } };
    const draft = engineCapabilities("llama.cpp", llama, glimmer);
    assert.equal(draft.evidence, "DFlash2 · draft file found");
    assert.equal(engineCapabilities("llama.cpp", llama, { acceleration: null }).evidence, null);
    assert.equal(engineCapabilities("llama.cpp", llama, { acceleration: "FastMTP" }).variable, "FAST_MTP_SERVER");
    for (const id of ["Basalt", "Infernix", "Strata", "NInfer", "llama.cpp"]) {
      const info = engineCapabilities(id, data.capabilities[id]);
      assert.ok(info.reference.source);
      assert.equal(info.evidence, null);
    }
    for (const draftPresent of [true, false]) {
      const pair = engineCapabilities("llama.cpp", llama, { acceleration: "FastMTP", draftPresent });
      assert.match(pair.reference.source, /f280b2698/);
      assert.match(pair.evidence, draftPresent ? /found/ : /missing/);
    }
    assert.equal(basalt.speculation, "Automatic · Off · DFlash2 · MTP");
    const { default: docker } = await server.ssrLoadModule("/examples/engines/docker.json");
    const container = engineCapabilities(docker.id, docker.engine);
    assert.deepEqual(container.kv, []);
    assert.equal(container.image, docker.engine.cli.docker.image);
    const custom = engineCapabilities("Custom", { ...example.engine, kvTypes: ["fp8"],
      specOptions: ["none","custom"], cli: { ...example.engine.cli, args: ["{kv}", "{spec}"] } });
    assert.equal(custom.reference, undefined);
    assert.deepEqual(custom.kv, ["FP8"]);
    assert.deepEqual(custom.methods, ["custom"]);
    const { describeFile } = await server.ssrLoadModule("/src/Inventory.tsx");
    assert.deepEqual(describeFile("model-Q4_K_M.gguf", 2 ** 30), {
      stem: "model-Q4_K_M", quant: "Q4_K_M", size: "1.00 GiB",
    });
    assert.equal(describeFile("Qwen4-35B.basalt").quant, undefined);
    assert.equal(describeFile("strata-test.json", null).size, null);
    const running = { ...data.status, phase: "ready", backend: "Basalt", model: pack.file };
    for (const tab of ["models", "engines"]) {
      const html = renderToStaticMarkup(createElement(Inventory, { data: local, tab, status: running }));
      assert.equal(html.split("running-label").length, 2);
    }
    const { default: Help, guides } = await server.ssrLoadModule("/src/Help.tsx");
    const { tabs } = await server.ssrLoadModule("/src/tabs.ts");
    const help = renderToStaticMarkup(createElement(Help, { navigate() {} }));
    assert.doesNotMatch(help, /Keep logs off|No logs/);
    assert.match(help, /Search help.*Start a model.*Open Models/s);
    assert.equal(new Set(guides.map(g => g.title)).size, guides.length);
    for (const guide of guides) {
      assert.ok(Object.hasOwn(tabs, guide.target));
      assert.ok(guide.steps.length > 0 && help.includes(guide.title));
    }
    const { Sparkline } = await server.ssrLoadModule("/src/Performance.tsx");
    const chart = unavailable => renderToStaticMarkup(createElement(Sparkline, {
      label: "Power", unit: "W", values: [99, 0], live: true, unavailable,
    }));
    assert.match(chart(false), />0\.0<em>W/);
    assert.doesNotMatch(chart(true), /99|0\.0<em>/);
    assert.match(chart(true), /Sensor unavailable/);
  } finally {
    delete globalThis.window;
    await server.close();
  }
});
