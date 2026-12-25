import assert from "node:assert/strict";
import test from "node:test";
import { connection, endpoint, recipes, servedModels } from "../src/clientConfigs.ts";

const id = "local/Example-35B";
const status = {
  phase: "ready",
  preset: {
    runtime: { modelId: id, context: 196608, model: "PRIVATE_FILE", backend: "PRIVATE_BACKEND" },
    generation: { maxTokens: 16384, token: "PRIVATE_KEY" },
  },
};
const info = connection(status, id, true);
const render = label => recipes.find(recipe => recipe.label === label).render(info);

test("every client uses only connection fields and supports unknown limits", () => {
  assert.equal(new Set(recipes.map(recipe => recipe.label)).size, recipes.length);
  for (const recipe of recipes) {
    const text = recipe.render(info);
    assert.ok(text.includes(id) && text.includes(endpoint), recipe.label);
    assert.doesNotMatch(text, /PRIVATE_|undefined/);
    const external = recipe.render(connection(status, "another-model", true));
    assert.doesNotMatch(external, /196608|16384|undefined|PRIVATE_|Example-35B/);
    assert.ok(external.includes("another-model"));
  }
});

test("external servers cannot inherit an old preset even with a matching id", () => {
  const external = connection({ ...status, phase: "connected" }, id, true);
  assert.equal(external.context, undefined);
  assert.equal(external.output, undefined);
});

test("model names cannot embed client substitutions or new config fields", () => {
  for (const name of ["", "bad\nfield", "!command", "$API_KEY", "{file:bad}", "bad\"name"]) {
    assert.throws(() => connection(status, name, true), /alias/);
  }
});

test("client limits require a context binding and cannot exceed the context", () => {
  const unknown = connection(status, id, false);
  for (const recipe of recipes) assert.doesNotMatch(recipe.render(unknown), /196608|16384/);
  const small = { ...status.preset, runtime: { ...status.preset.runtime, context: 4096 } };
  assert.equal(connection({ ...status, preset: small }, id, true).output, 4096);
});

test("portable and Pi configurations use exact model limits", () => {
  assert.deepEqual(JSON.parse(render("Any agent")), {
    baseUrl: endpoint, model: id, contextWindow: 196608, maxOutputTokens: 16384,
  });
  const provider = JSON.parse(render("Pi")).providers["inference-host"];
  assert.equal(provider.models[0].id, id);
  assert.equal(provider.models[0].contextWindow, 196608);
  assert.equal(provider.models[0].maxTokens, 16384);
  assert.equal(provider.api, "openai-completions");
});

test("OpenCode versions use independent schemas", () => {
  const v1 = JSON.parse(render("OpenCode v1")).provider["inference-host"];
  const v2 = JSON.parse(render("OpenCode v2")).providers["inference-host"];
  assert.equal(v1.options.baseURL, endpoint);
  assert.equal(v2.settings.baseURL, endpoint);
  assert.equal(v1.models[id].limit.output, 16384);
  assert.ok(Object.hasOwn(v2.models, id));
  assert.equal(v2.npm, undefined);
});

test("Codex uses a separate Responses provider", () => {
  assert.match(render("Codex CLI"), /\[model_providers\.inference-host\]/);
  assert.match(render("Codex CLI"), /wire_api = "responses"/);
});

test("model lookup rejects empty and invalid results, drops duplicate IDs and prevents redirects", async t => {
  const mock = t.mock.method(globalThis, "fetch", async (url, options) => {
    assert.equal(url, endpoint + "/models");
    assert.equal(options.redirect, "error");
    return Response.json({ data: [{ id }, { id }, { id: "other" }] });
  });
  assert.deepEqual(await servedModels(), [id, "other"]);
  for (const data of [[], [{ id: "" }], [null], [{ id: 1 }]]) {
    mock.mock.mockImplementation(async () => Response.json({ data }));
    await assert.rejects(servedModels(), /No valid model/);
  }
  mock.mock.mockImplementation(async () => new Response("PRIVATE_ERROR", { status: 403 }));
  await assert.rejects(servedModels(), { message: "GET /v1/models returned HTTP 403" });
});
