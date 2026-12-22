import assert from "node:assert/strict";
import test from "node:test";
import { createServer } from "vite";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";

test("production workspace exposes hosting and storage controls", async () => {
  const server = await createServer({
    configFile: false,
    optimizeDeps: { noDiscovery: true, include: [] },
    server: { middlewareMode: true, hmr: false, ws: false, watch: null },
    appType: "custom",
  });
  try {
    const { TabBar } = await server.ssrLoadModule("/src/TabBar.tsx");
    const { default: Inventory } = await server.ssrLoadModule("/src/Inventory.tsx");
    const { loadBootstrap } = await server.ssrLoadModule("/src/api.ts");
    const nav = renderToStaticMarkup(createElement(TabBar, { tab: "control" }));
    assert.match(nav, /Runtime.*Engines.*Models.*Monitor/);
    assert.doesNotMatch(nav, /Chat|Benchmark|Search|History/);
    globalThis.window = {};
    const data = await loadBootstrap();
    const { Track } = await server.ssrLoadModule("/src/Track.tsx");
    const renderMonitor = (backend, capabilities) => renderToStaticMarkup(createElement(Track, {
      capabilities,
      status: { ...data.status, phase: "ready", backend },
      noLogs: true, logs: ["private test line"],
    }));
    const monitor = renderMonitor("Basalt", data.capabilities);
    const { draftSummary } = await server.ssrLoadModule("/src/Performance.tsx");
    assert.match(monitor, /Drafts accepted/);
    assert.match(draftSummary(5369, 3138), /^58.4%/);
    assert.equal(draftSummary(0, 0), "No proposals yet");
    assert.equal(draftSummary(null, null), "Unavailable");
    assert.match(draftSummary(10, 0), /^0.0%/);
    const { EnginePanel } = await server.ssrLoadModule("/src/panels/EnginePanel.tsx");
    const { defaultRuntime } = await server.ssrLoadModule("/src/runtimeSettings.ts");
    const pack = { file: "pack.basalt", id: "pack", backend: "Basalt", acceleration: "DFlash2 + MTP" };
    const local = { ...data, models: { ...data.models, Basalt: [pack] } };
    const engine = renderToStaticMarkup(createElement(EnginePanel, {
      data: local, runtime: defaultRuntime(local, "Basalt"), dockerNames: null,
    }));
    assert.match(engine, /Engine default.*DFlash2 \+ MTP/s);
    assert.doesNotMatch(engine, />OFF</);
    assert.doesNotMatch(engine, /Qwen4-35B-A3B/);
    const { speculationSetting } = await server.ssrLoadModule("/src/runtimeSettings.ts");
    assert.equal(speculationSetting({ backend: "Infernix", spec: "none" }, data.capabilities.Infernix), "OFF");
    assert.equal(speculationSetting({ backend: "NInfer", spec: "none" }, data.capabilities.NInfer), "Engine default");
    const { default: example } = await server.ssrLoadModule("/examples/engines/example.json");
    assert.match(renderMonitor(example.id, { [example.id]: example.engine }), /Avg decode/);
    assert.doesNotMatch(renderMonitor("Basalt", { Basalt: {} }), /Avg decode/);
    assert.match(monitor, /Avg decode.*Prefill.*Avg first token/s);
    assert.doesNotMatch(monitor, /Event log|private test line/);
    const view = (tab) => renderToStaticMarkup(createElement(Inventory, { data, tab, status: data.status }));
    const engines = view("engines");
    assert.match(engines, /ninfer:local/);
    assert.match(engines, /BASALT_SERVER/);
    const models = view("models");
    assert.equal(models.split("qwen3_8_27b.ninfer").length, 2);
    assert.match(models, /NInfer volume/);
    assert.match(models, /Rescan files/);
  } finally {
    delete globalThis.window;
    await server.close();
  }
});
