// Bridge the real editor defaults to the Rust registry and launch planner.
// Fixtures live in a temporary directory. No engine or Docker process runs.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { engineIds, previewCapabilities } from "../src/engines.ts";
import { defaultRuntime, generationDefaults, generationEffortsFor, resolveEffort } from "../src/runtimeSettings.ts";

assert.ok(process.argv.length <= 3, "Expected one engine directory");
const directory = resolve(process.argv[2] ?? "examples/engines");
const files = readdirSync(directory).filter(name => /\.json$/i.test(name)).sort();
assert.ok(files.length, "No engine JSON files in " + directory);

const work = mkdtempSync(join(tmpdir(), "inference host check-"));
try {
  const server = join(work, "fake.exe");
  writeFileSync(server, "", { mode: 0o700 });
  const env = {
    ...process.env,
    INFERENCE_HOST_FIXTURE: work,
    INFERENCE_HOST_ENGINE_DIR: directory,
    INFERENCE_HOST_MODEL_DIR: work,
    INFERENCE_HOST_MODEL_PROFILES: join(work, "profiles.json"),
    INFERENCE_HOST_DATA_DIR: work,
    INFERENCE_HOST_SETTINGS: join(work, "empty.toml"),
  };
  writeFileSync(env.INFERENCE_HOST_SETTINGS, "");
  writeFileSync(env.INFERENCE_HOST_MODEL_PROFILES, JSON.stringify({ version: 1, models: [] }));

  const presets = files.map(name => {
    const path = join(directory, name);
    try {
      const { id, engine } = JSON.parse(readFileSync(path, "utf8").replace(/^\uFEFF/, ""));
      const { extension, env: variable } = engine.cli;
      // Never use unvalidated input as a filename or process variable.
      assert.match(extension, /^[a-z0-9]+$/, "invalid cli.extension");
      if (variable) {
        assert.match(variable, /^[A-Z0-9_]*_SERVER$/, "invalid cli.env");
        env[variable] = server;
      }
      const file = "Example model & 1." + extension.toUpperCase();
      writeFileSync(join(work, file), "");
      const model = { file, id: "Example model & 1", backend: id };
      const capabilities = { ...previewCapabilities, [id]: engine };
      assert.ok(engineIds(capabilities).includes(id), "engine missing from picker");
      const runtime = defaultRuntime({ capabilities, models: { [id]: [model] } }, id);
      const reasoningEffort = resolveEffort(generationEffortsFor(engine), generationDefaults.reasoningEffort);
      return { schemaVersion: 1, name: "Smoke test", runtime, generation: { ...generationDefaults, reasoningEffort } };
    } catch (error) {
      throw new Error(path + " — " + error.message);
    }
  });
  writeFileSync(join(work, "presets.json"), JSON.stringify(presets));

  const result = spawnSync("cargo", [
    "test", "--locked", "--manifest-path", "src-tauri/Cargo.toml", "--lib",
    "--", "--exact", "engines::contract::editor_presets_plan_without_launching", "--ignored", "--nocapture",
  ], { env, encoding: "utf8", stdio: ["ignore", "pipe", "inherit"] });
  if (result.error) throw result.error;
  process.stdout.write(result.stdout);
  assert.equal(result.status, 0, "Engine contract failed");
  assert.equal(result.stdout.split("\n").filter(line => line.startsWith("Verified ")).length,
    files.length, "Expected a launch plan for every definition");
} finally {
  rmSync(work, { recursive: true, force: true });
}
