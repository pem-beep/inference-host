// Opt in only for processes launched by this panel. Keep original files for rollback.
import fs from "node:fs";
import path from "node:path";

const root = process.argv[2] ?? (process.env.BASALT_SERVER && path.dirname(path.dirname(process.env.BASALT_SERVER)));
if (!root) throw new Error("Pass the Basalt installation directory or set BASALT_SERVER.");
const guard = 'os.environ.get("LLM_PANEL_NO_LOGS") == "1"';
const patches = [
  ["monitor.py", s => s.replace("import json", "import json\nimport os")
    .replace("    def begin(self, path: str, req: dict):", line => line + "\n        if " + guard + ":\n            return")],
  ["engine/modelfile.py", s => s.replace('"log": str(cdir / "engine.log")', '"log": None if ' + guard + ' else str(cdir / "engine.log")')],
  ["util/logbuf.py", s => s.replace("        now = round(time.time(), 3)", "        if " + guard + ":\n            return\n        now = round(time.time(), 3)")],
  ["service_finish.py", s => s.replace("import threading", "import os\nimport threading")
    .replace(/        self\.history\.append\(\{[^]*?        self\._note_best\(self\.history\[-1\]\)/, block =>
      "        if not (" + guard + "):\n" + block.split("\n").map(line => "    " + line).join("\n"))],
];
const updates = [];
for (const [file, patch] of patches) {
  const target = path.join(root, "serve", file);
  const original = fs.readFileSync(target, "utf8");
  if (original.includes(guard)) continue;
  const result = patch(original.replaceAll("\r\n", "\n"));
  if (!result.includes(guard)) throw Error("Unsupported Basalt version in " + target);
  updates.push([target, result]);
}
for (const [target, result] of updates) {
  fs.copyFileSync(target, target + ".before-panel", fs.constants.COPYFILE_EXCL);
  fs.writeFileSync(target, result);
}
