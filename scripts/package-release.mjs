import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { chmodSync, copyFileSync, lstatSync, mkdirSync, mkdtempSync, renameSync, rmSync } from "node:fs";
import { dirname, join } from "node:path";
import { pathToFileURL } from "node:url";
import sources from "./source-files.json" with { type: "json" };

// Git for Windows may put GNU tar first on PATH. Windows ships a ZIP-capable bsdtar.
const windows = process.platform === "win32";
const tar = windows ? join(process.env.SystemRoot, "System32", "tar.exe") : "tar";
// Only ship definitions reviewed for source export. A checkout can have local JSON files too.
const definitions = sources.filter(path => /^engines\/[\w.-]+\.json$/.test(path));

export function packageRelease(root, metadata) {
  if ((!windows && process.platform !== "linux") || process.arch !== "x64") {
    throw Error("Build releases on x86-64 Windows or Linux");
  }
  const suffix = windows ? ".exe" : "";
  const name = windows ? "inference-host-windows-x86_64.zip" : "inference-host-linux-x86_64.tar.gz";
  const bins = metadata.packages.flatMap(pkg => pkg.targets).filter(target => target.kind.includes("bin"));
  assert.equal(bins.length, 1, "Expected a single desktop binary in Cargo metadata");
  assert.match(bins[0].name, /^[A-Za-z0-9_-]+$/);
  // Never archive the Cargo output directory. It can contain local settings, models and logs.
  const files = [
    [join(metadata.target_directory, "release", bins[0].name + suffix), "inference-host" + suffix, 0o755],
    [join(root, "LICENSE"), "LICENSE", 0o644],
    [join(root, "src", "fonts", "NOTICES.txt"), "FONT-NOTICES.txt", 0o644],
    [join(root, "THIRD-PARTY-NOTICES.txt"), "THIRD-PARTY-NOTICES.txt", 0o644],
    [join(root, "skills/inference-host/SKILL.md"), "skills/inference-host/SKILL.md", 0o644],
    ...definitions.map(path => [join(root, path), path, 0o644]),
  ];
  const stage = mkdtempSync(join(root, ".package-"));
  try {
    for (const [source, filename, mode] of files) {
      const stat = lstatSync(source);
      if (!stat.isFile() || !stat.size) throw Error("Expected a nonempty regular file: " + source);
      const dest = join(stage, filename);
      mkdirSync(dirname(dest), { recursive: true });
      copyFileSync(source, dest);
      chmodSync(dest, mode);
    }
    const flags = windows ? ["-a", "-cf"] : ["--owner=0", "--group=0", "--numeric-owner", "-czf"];
    const paths = files.map(([, filename]) => filename);
    const archive = (...args) => execFileSync(tar, args, { cwd: stage, encoding: "utf8" });
    archive(...flags, name, ...paths);
    assert.deepEqual(archive("-tf", name).trimEnd().split(/\r?\n/), paths);
    if (!windows) assert.match(archive("-tvf", name, paths[0]), /^-rwxr-xr-x /);
    const output = join(root, "release", name);
    mkdirSync(join(root, "release"), { recursive: true });
    renameSync(join(stage, name), output);
    return output;
  } finally {
    rmSync(stage, { recursive: true, force: true });
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const root = join(import.meta.dirname, "..");
  const metadata = execFileSync("cargo", [
    "metadata", "--locked", "--no-deps", "--format-version", "1", "--manifest-path", "src-tauri/Cargo.toml",
  ], { cwd: root, encoding: "utf8" });
  console.log(packageRelease(root, JSON.parse(metadata)));
}
