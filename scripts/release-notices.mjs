// Read only the dependency trees that built this platform's app. No registry requests.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { lstatSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";

const json = path => JSON.parse(readFileSync(path, "utf8"));
const host = execFileSync("rustc", ["-vV"], { encoding: "utf8" }).match(/^host: (.+)$/m)[1];
const metadata = JSON.parse(execFileSync("cargo", [
  "metadata", "--locked", "--offline", "--format-version", "1",
  "--manifest-path", "src-tauri/Cargo.toml", "--filter-platform", host,
], { encoding: "utf8", maxBuffer: 64 * 1024 * 1024 }));
const app = json("package.json");
const lock = json("package-lock.json");
const crate = metadata.packages.find(pkg => pkg.id === metadata.resolve.root);
assert.equal(crate.name, app.name);
for (const version of [lock.version, lock.packages[""].version, crate.version, json("src-tauri/tauri.conf.json").version]) {
  assert.equal(version, app.version, "Release versions must agree");
}
if (process.env.GITHUB_REF_TYPE === "tag") {
  assert.equal(process.env.GITHUB_REF_NAME, "v" + app.version, "Tag must match the application version");
}

const entries = [];
const texts = new Map();
function include(dir, name, version, license, source) {
  const references = [];
  for (const file of readdirSync(dir).sort()) {
    if (!/^(licen[cs]e|copying|copyright|notice|unlicense)([._-]|$)/i.test(file)) continue;
    const path = join(dir, file);
    if (!lstatSync(path).isFile()) continue;
    const text = readFileSync(path, "utf8").replaceAll("\r\n", "\n").trim();
    if (!text) continue;
    if (!texts.has(text)) texts.set(text, texts.size + 1);
    references.push("[" + texts.get(text) + "]");
  }
  entries.push(`${name} ${version} — ${license} ${references.join(" ")}\n${source}`);
}
for (const pkg of metadata.packages.filter(pkg => pkg.source)) {
  include(dirname(pkg.manifest_path), pkg.name, pkg.version, pkg.license ?? pkg.license_file,
    `https://crates.io/crates/${pkg.name}/${pkg.version}`);
}
for (const [dir, pkg] of Object.entries(lock.packages)) {
  if (!dir || pkg.dev) continue;
  const { name, version, license } = json(join(dir, "package.json"));
  assert.equal(version, pkg.version);
  include(dir, name, version, license, `https://www.npmjs.com/package/${name}/v/${version}`);
}
writeFileSync("THIRD-PARTY-NOTICES.txt", [
  "Inference Host " + app.version + " — third-party software",
  "Dependencies, including build dependencies, with their upstream licenses and source links.\n" +
    "Numbers refer to the license and notice files included in each package where available.",
  ...entries.sort(), ...Array.from(texts, ([text, id]) => `[${id}]\n${text}`),
].join("\n\n") + "\n");
