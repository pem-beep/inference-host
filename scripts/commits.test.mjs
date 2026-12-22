import assert from "node:assert/strict";
import test from "node:test";
import { parse, notes } from "./commits.mjs";

test("check PR titles and commit subjects", () => {
  assert.equal(parse("chore: update dependencies").type, "chore");
  assert.equal(parse("feat(ui): show status").scope, "ui");
  for (const title of ["feature: add", "fix(): bad", "docs: ", "constructor: invalid", "update"]) {
    assert.throws(() => parse(title), /Conventional Commit/);
  }
});

test("draft notes group changes and put migrations first", () => {
  const text = notes(["fix: reconnect", "feat(api)!: update protocol",
    "chore: update build", "refactor: clean up", "feat: add profiles",
    "fix(config): replace key\r\n\r\nBREAKING CHANGE: use model_id"]);
  assert.ok(text.startsWith("## Breaking changes\n\n- **api** update protocol"));
  assert.ok(text.includes("replace key (use model_id)"));
  assert.equal(text.match(/## Maintenance/g).length, 1);
  assert.ok(text.includes("## Features\n\n- add profiles"));
  assert.ok(text.includes("## Fixes\n\n- reconnect"));
  assert.equal(notes([]), "");
});
