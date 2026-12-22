// Build a history-free archive from a reviewed allowlist in the committed tree.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { lstatSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

process.chdir(fileURLToPath(new URL("../", import.meta.url)));
const git = (...args) => execFileSync("git", args, { maxBuffer: 32 * 1024 * 1024 });
// Preflight can run before the first commit. Only export from a committed tree.
const check = process.argv[2] === "--check";
const tree = check ? null : git("rev-parse", "HEAD^{tree}").toString().trim();
const manifest = "scripts/source-files.json";
const files = JSON.parse((check ? readFileSync(manifest) : git("show", tree + ":" + manifest)).toString());
if (!Array.isArray(files) || !files.length || new Set(files).size !== files.length) {
  throw Error("Expected a nonempty list of unique source files");
}
const listing = check
  ? git("ls-files", "-z", "--cached", "--others", "--exclude-standard")
  : git("ls-tree", "-r", "--name-only", "-z", tree);
const tracked = new Set(listing.toString().split("\0").filter(Boolean));
const blocked = /(?:^|\/)(?:docs\/local\/|AGENTS\.local|engines\.local\/|presets\.json$|runtime\.json$|no-logs$|\.local-build-path|\.env|settings\.local|env\.local|\.git\/|\.pi-lens|models\/|data\/)|\.(?:local\.toml|local\.json|pem|key|exe|dll|log|gguf|ninfer|infernix|basalt|safetensors)$/i;
for (const path of files) {
  if (!tracked.has(path) || (check && !lstatSync(path).isFile()) || blocked.test(path) || !/^[a-zA-Z0-9._/-]+$/.test(path)) {
    throw Error("Missing or disallowed source entry: " + path);
  }
}
if (check) {
  const extra = [...tracked].filter(path => !files.includes(path));
  if (extra.length) throw Error("Review files outside the source manifest\n" + extra.join("\n"));
}
// Public examples should work regardless of the drive used for the checkout.
for (const path of files.filter(name => name.endsWith(".md") || name === "scripts/env.example.ps1")) {
  const text = (check ? readFileSync(path) : git("show", tree + ":" + path)).toString();
  if (/\b[A-Za-z]:[\\/]/.test(text)) {
    throw Error("Use repository-relative paths in public examples: " + path);
  }
}
// Machine paths can look innocuous enough to pass a generic secret scanner.
const settings = (check ? readFileSync("settings.toml") : git("show", tree + ":settings.toml")).toString();
for (const line of settings.split(/\r?\n/)) {
  const entry = line.trim();
  if (!entry || entry.startsWith("#")) continue;
  if (!/^(?:model_dir = "models"|data_dir = "data\/llm-control-panel"|[a-z0-9_]+ = "")$/.test(entry)) {
    throw Error("Keep settings.toml neutral. Put personal paths in settings.local.toml.");
  }
}
const patterns = [
  "hf_[a-zA-Z0-9]{25,}|sk-[a-zA-Z0-9_-]{25,}|gh[pousr]_[A-Za-z0-9]{25,}|AKIA[0-9A-Z]{16}",
  "BEGIN [A-Z ]*PRIVATE KEY|[A-Za-z]:[/\\\\](Users|Dev|AI|Docker)[/\\\\]",
];
try {
  const paths = git("grep", ...(check ? ["--untracked"] : []), "-IlE", patterns.join("|"), ...(check ? [] : [tree]), "--", ...files);
  throw Error("Review sensitive content in these files before export:\n" + paths.toString());
} catch (error) {
  if (error.status !== 1) throw error; // git grep exits 1 for no matches
}
if (check) {
  console.log(files.length + " working files passed the source checks. No archive written.");
  process.exit(0);
}
const zip = git("archive", "--format=zip", "--prefix=inference-host/", tree, "--", ...files);
const sha = createHash("sha256").update(zip).digest("hex");
mkdirSync("public-export", { recursive: true });
const name = "inference-host-" + tree.slice(0, 12) + ".zip";
writeFileSync("public-export/" + name, zip);
writeFileSync("public-export/" + name + ".sha256", sha + "  " + name + "\n");
console.log(files.length + " committed files in public-export/" + name);
console.log("SHA-256 " + sha);
