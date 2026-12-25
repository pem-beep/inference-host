import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";
import test from "node:test";
import docker from "../examples/engines/docker.json" with { type: "json" };
import native from "../examples/engines/example.json" with { type: "json" };
import profiles from "../src/modelProfiles.json" with { type: "json" };
import schema from "../schema/engine-v1.schema.json" with { type: "json" };
import { generationDefaults } from "../src/runtimeSettings.ts";

test("schema completions match the launcher's tokens and the editor's generation fields", () => {
  const rust = readFileSync(new URL("../src-tauri/src/engines/arguments.rs", import.meta.url), "utf8");
  const tokens = [...rust.matchAll(/serde\(rename\s*=\s*"(\{\w+\})"\)/g)].map(match => match[1]);
  const { runtimeToken, generationToken } = schema.definitions;
  assert.deepEqual([...runtimeToken.enum, ...generationToken.enum].sort(), tokens.sort());
  assert.deepEqual([...generationToken.enum].sort(), Object.keys(generationDefaults).map(key => "{" + key + "}").sort());
});

test("engine schema validates native and Docker files and requires a binding for each choice", t => {
  const cases = [];
  function check(label, valid, file, edit = () => {}) {
    const copy = structuredClone(file);
    edit(copy.engine, copy.engine.cli);
    cases.push({ label, valid, json: JSON.stringify(copy) });
  }
  check("native example", true, native);
  check("Docker example", true, docker);
  check("editor reference", true, { ...native, $schema: "../schema/engine-v1.schema.json" });
  check("unknown property", false, { ...native, typo: "unknown" });
  check("wrong version", false, { ...native, version: 2 });
  check("both launch methods", false, docker, (_, cli) => cli.env = "ALT_SERVER");
  check("working directory in Docker", false, docker, (_, cli) => cli.workingDir = "parent");
  check("Docker option as image", false, docker, (_, cli) => cli.docker.image = "--privileged");
  check("missing model", false, native, (_, cli) => cli.args = ["--alias", "{alias}"]);
  check("embedded token", false, native, (_, cli) => cli.args.push("--alias={alias}"));
  check("unknown token", false, native, (_, cli) => cli.args.push("{temprature}"));
  check("invalid optional pair", false, native, (_, cli) => cli.optionalArgs = [["--kv", "{kv}"]]);
  check("invalid reservation flag", false, native, (_, cli) => cli.kvPoolFlag = "--kv-pool full");
  const field = { id: "mode", label: "Mode", flag: "--mode" };
  for (const [label, valid, props] of [
    ["bounded number", true, { type: "number", min: 0, default: 0.25 }],
    ["fractional integer", false, { type: "integer", default: 0.5 }],
    ["unsafe integer", false, { type: "integer", max: 2 ** 53 }],
    ["switch", true, { type: "boolean", default: false }],
    ["switch with choices", false, { type: "boolean", options: ["on"] }],
    ["choice", true, { type: "choice", options: ["small", "large"] }],
    ["missing choices", false, { type: "choice" }],
    ["choice flag", false, { type: "choice", options: ["--host"] }],
    ["invalid flag", false, { type: "number", flag: "--arg=1" }],
    ["reserved ID", false, { type: "number", id: "constructor" }],
    ["unknown field", false, { type: "number", extra: true }],
  ]) check(label, valid, docker, (_, cli) => cli.controls = [{ ...field, ...props }]);
  const drafter = { id: "drafter", label: "Drafter", flag: "--drafter", type: "choice", options: ["off", "dflash2", "mtp"], omit: "off" };
  const enabled = { id: "enabled", label: "Enabled", flag: "--enable", type: "boolean" };
  const unlessOff = { control: "drafter", notEquals: "off" };
  const window = { id: "draftWindow", label: "Draft window", flag: "--spec", type: "integer", min: 2, when: unlessOff };
  for (const [label, valid, props] of [
    ["inactive integer below min", true, { inactiveValue: 0 }],
    ["inactive number", true, { type: "number", inactiveValue: 0.5 }],
    ["choice condition", true, { when: { control: "drafter", equals: "mtp" } }],
    ["boolean condition", true, { when: { control: "enabled", equals: true } }],
    ["boolean notEquals", true, { when: { control: "enabled", notEquals: false } }],
    ["null condition", false, { when: null }],
    ["missing parent", false, { when: { equals: true } }],
    ["missing comparison", false, { when: { control: "drafter" } }],
    ["both comparisons", false, { when: { ...unlessOff, equals: "mtp" } }],
    ["unknown condition field", false, { when: { ...unlessOff, extra: true } }],
    ["numeric comparison", false, { when: { control: "drafter", equals: 0 } }],
    ["null comparison", false, { when: { control: "enabled", notEquals: null } }],
    ["invalid comparison option", false, { when: { control: "drafter", equals: "--flag" } }],
    ["omit on integer", false, { omit: "off" }],
    ["null omit", false, { type: "choice", min: undefined, options: ["off"], omit: null }],
    ["unconditional inactive value", false, { when: undefined, inactiveValue: 0 }],
    ["inactive value with equals", false, { when: { control: "enabled", equals: true }, inactiveValue: 0 }],
    ["inactive value on switch", false, { type: "boolean", min: undefined, inactiveValue: 0 }],
    ["fractional inactive integer", false, { inactiveValue: 0.5 }],
    ["unsafe inactive integer", false, { inactiveValue: 2 ** 53 }],
    ["string inactive value", false, { inactiveValue: "0" }],
    ["null inactive value", false, { inactiveValue: null }],
  ]) check(label, valid, native, (_, cli) => cli.controls = [drafter, enabled, { ...window, ...props }]);
  check("missing KV binding", false, native, engine => engine.kvTypes.push("q8"));
  check("missing speculation binding", false, docker, engine => engine.specOptions.push("mtp"));
  check("both bindings", true, native, (engine, cli) => {
    engine.kvTypes.push("q8");
    engine.specOptions.push("mtp");
    cli.args.push("--cache", "{kv}", "--spec", "{spec}");
    cli.kvPoolFlag = "--kv-pool";
  });

  validate(t, "engine", cases);
});

test("profile schema accepts the shipped models and rejects ambiguous paths and launch options", t => {
  const cases = [{ label: "built-ins", valid: true, json: JSON.stringify(profiles) }];
  for (const [label, valid, profile] of [
    ["alias", true, { alias: "other", context: 8192 }],
    ["nested path", true, { file: "folder/My model.GGUF" }],
    ["parent directory", false, { file: "folder/../a.gguf" }],
    ["absolute path", false, { projector: "/a.gguf" }],
    ["drive letter", false, { file: "C:/a.gguf" }],
    ["wrong type", false, { context: "4k" }],
    ["unknown binding", false, { draft: { kind: "custom", file: "d.gguf" } }],
    ["arbitrary arguments", false, { args: ["--help"] }],
  ]) {
    const json = JSON.stringify({ version: 1, models: [{ file: "main.gguf", ...profile }] });
    cases.push({ label, valid, json });
  }
  validate(t, "model-profiles", cases);
});

// Use the runner's built-in JSON Schema validator without adding an npm dependency.
function validate(t, name, cases) {
  const command = [
    "if ($PSVersionTable.PSVersion -lt [version]'7.4') { exit 77 }",
    "$schema = Get-Content -Raw -LiteralPath schema/" + name + "-v1.schema.json",
    "$cases = [Console]::In.ReadToEnd() | ConvertFrom-Json",
    "$cases | ForEach-Object { Test-Json -Json $_ -Schema $schema -ErrorAction SilentlyContinue } | ConvertTo-Json -Compress",
  ].join("; ");
  const run = spawnSync("pwsh", ["-NoProfile", "-NonInteractive", "-Command", command], {
    cwd: new URL("../", import.meta.url), encoding: "utf8", input: JSON.stringify(cases.map(c => c.json)),
  });
  if (run.error?.code === "ENOENT" || run.status === 77) return t.skip("Requires PowerShell 7.4+");
  if (run.error) throw run.error;
  assert.equal(run.status, 0, run.stderr);
  const results = JSON.parse(run.stdout);
  cases.forEach(({ label, valid }, index) => assert.equal(results[index], valid, label));
}
