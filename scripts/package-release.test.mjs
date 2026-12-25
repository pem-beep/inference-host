import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { packageRelease } from "./package-release.mjs";

const windows = process.platform === "win32";
const suffix = windows ? ".exe" : "";
const supported = process.arch === "x64" && (windows || process.platform === "linux");
const definitions = ["basalt.json", "infernix.json", "llama.cpp.json", "ninfer.json", "strata.json"];

function fixture(t) {
  const root = mkdtempSync(join(tmpdir(), "host package "));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const target = join(root, "custom target");
  const build = join(target, "release");
  mkdirSync(build, { recursive: true });
  mkdirSync(join(root, "src", "fonts"), { recursive: true });
  writeFileSync(join(root, "LICENSE"), "MIT");
  writeFileSync(join(root, "src", "fonts", "NOTICES.txt"), "font licenses");
  writeFileSync(join(root, "THIRD-PARTY-NOTICES.txt"), "dependency licenses");
  mkdirSync(join(root, "skills/inference-host"), { recursive: true });
  writeFileSync(join(root, "skills/inference-host/SKILL.md"), "setup workflow");
  writeFileSync(join(root, "skills/inference-host/private.txt"), "local");
  mkdirSync(join(root, "engines"));
  for (const file of definitions) {
    copyFileSync(join(import.meta.dirname, "../engines", file), join(root, "engines", file));
  }
  writeFileSync(join(root, "engines", "private.json"), "local");
  const metadata = {
    target_directory: target,
    packages: [{ targets: [{ name: "host_lib", kind: ["rlib"] }, { name: "desktop", kind: ["bin"] }] }],
  };
  return { root, metadata, build, binary: join(build, "desktop" + suffix) };
}

test("release extracts only the app, notices, setup skill and reviewed definitions", { skip: !supported }, t => {
  const { root, metadata, build, binary } = fixture(t);
  const bytes = Buffer.from([0, 13, 10, 255, 42]);
  writeFileSync(binary, bytes, { mode: 0o600 });
  for (const file of ["settings.local.toml", "settings.toml", "run.bat", "presets.json", "model.gguf"]) {
    writeFileSync(join(build, file), "private");
  }
  const archive = packageRelease(root, metadata);
  const name = windows ? "inference-host-windows-x86_64.zip" : "inference-host-linux-x86_64.tar.gz";
  assert.equal(archive, join(root, "release", name));
  assert.deepEqual(readdirSync(join(root, "release")), [name]);
  const dest = join(root, "unpacked");
  mkdirSync(dest);
  const tar = windows ? join(process.env.SystemRoot, "System32", "tar.exe") : "tar";
  execFileSync(tar, ["-xf", archive], { cwd: dest });
  const app = "inference-host" + suffix;
  assert.deepEqual(readdirSync(dest).sort(), ["FONT-NOTICES.txt", "LICENSE", "THIRD-PARTY-NOTICES.txt", "engines", app, "skills"]);
  assert.deepEqual(readdirSync(join(dest, "engines")).sort(), definitions);
  for (const file of definitions) {
    assert.deepEqual(readFileSync(join(dest, "engines", file)), readFileSync(join(root, "engines", file)));
  }
  assert.deepEqual(readdirSync(join(dest, "skills/inference-host")), ["SKILL.md"]);
  assert.equal(readFileSync(join(dest, "skills/inference-host/SKILL.md"), "utf8"), "setup workflow");
  assert.deepEqual(readFileSync(join(dest, app)), bytes);
  assert.equal(readFileSync(join(dest, "LICENSE"), "utf8"), "MIT");
  assert.equal(readFileSync(join(dest, "FONT-NOTICES.txt"), "utf8"), "font licenses");
  assert.equal(readFileSync(join(dest, "THIRD-PARTY-NOTICES.txt"), "utf8"), "dependency licenses");
  if (!windows) assert.ok(statSync(join(dest, app)).mode & 0o100);
});

test("a missing engine definition prevents a partial release", { skip: !supported }, t => {
  const { root, metadata, binary } = fixture(t);
  writeFileSync(binary, "app");
  rmSync(join(root, "engines", "basalt.json"));
  assert.throws(() => packageRelease(root, metadata), { code: "ENOENT" });
  assert.equal(existsSync(join(root, "release")), false);
  assert.equal(readdirSync(root).some(name => name.startsWith(".package-")), false);
});

test("missing builds and empty notices cannot produce an archive", { skip: !supported }, t => {
  const { root, metadata, binary } = fixture(t);
  assert.throws(() => packageRelease(root, metadata), { code: "ENOENT" });
  writeFileSync(binary, "app");
  writeFileSync(join(root, "THIRD-PARTY-NOTICES.txt"), "");
  assert.throws(() => packageRelease(root, metadata), /nonempty regular file/);
  assert.equal(existsSync(join(root, "release")), false);
  assert.equal(readdirSync(root).some(name => name.startsWith(".package-")), false);
});

test("reject unsafe or ambiguous Cargo targets", { skip: !supported }, t => {
  const { root, metadata } = fixture(t);
  const targets = metadata.packages[0].targets;
  targets[1].name = "../private";
  assert.throws(() => packageRelease(root, metadata), assert.AssertionError);
  targets.push({ name: "helper", kind: ["bin"] });
  assert.throws(() => packageRelease(root, metadata), /single desktop binary/);
});
