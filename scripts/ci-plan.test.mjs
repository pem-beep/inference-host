import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { plan } from "./ci-plan.mjs";

const version = JSON.parse(readFileSync("package.json", "utf8")).version;
const repo = "example/inference-host";
const tag = {
  GITHUB_EVENT_NAME: "push", GITHUB_REF_TYPE: "tag", GITHUB_REF_NAME: "v" + version,
  GITHUB_SHA: "abc", GITHUB_REPOSITORY: repo, GITHUB_RUN_ID: "77",
};
const main = {
  id: 42, event: "push", head_branch: "main", head_sha: tag.GITHUB_SHA,
  repository: { full_name: repo }, head_repository: { full_name: repo },
  status: "completed", conclusion: "success",
};
const windows = { name: "portable-Windows", expired: false };
const linux = { name: "portable-Linux", expired: false };
const rebuild = { mode: "desktop", runId: tag.GITHUB_RUN_ID };

function lookup(runs, artifacts = [windows, linux]) {
  const base = `repos/${repo}/actions`;
  return {
    request(path) {
      if (path === `${base}/runs/42/artifacts`) return { artifacts };
      assert.equal(path, `${base}/workflows/check.yml/runs?event=push&branch=main&head_sha=abc`);
      return { workflow_runs: runs };
    },
    wait: async () => {},
  };
}

test("only frontend PRs can skip desktop builds", async () => {
  const pr = { GITHUB_EVENT_NAME: "pull_request" };
  const files = () => ["src/App.tsx", "src/styles.css", "index.html", "README.md", "docs/guide.png"];
  assert.equal((await plan(pr, { files })).mode, "frontend");
  for (const path of ["engines/basalt.json", "src/api.ts", "src-tauri/build.rs", "package-lock.json", "unknown"]) {
    assert.equal((await plan(pr, { files: () => [...files(), path] })).mode, "desktop");
  }
  assert.equal((await plan(pr, { files: () => [] })).mode, "desktop");
  assert.equal((await plan({ GITHUB_EVENT_NAME: "push", GITHUB_REF_TYPE: "branch" }, { files })).mode, "desktop");
});

test("a tag must match the package version even if both archives exist", async () => {
  await assert.rejects(plan({ ...tag, GITHUB_REF_NAME: "v-invalid" }, lookup([main])), /Tag must match/);
});

test("only a successful push to this repository's main at the tagged commit qualifies", async () => {
  assert.deepEqual(await plan(tag, lookup([main])), { mode: "reuse", runId: main.id });
  for (const change of [
    { event: "pull_request" }, { head_branch: "dev" }, { head_sha: "def" }, { conclusion: "failure" },
    { repository: { full_name: "fork/host" } }, { head_repository: null }, { id: undefined },
  ]) {
    assert.deepEqual(await plan(tag, lookup([{ ...main, ...change }])), rebuild);
  }
});

test("a missing or expired archive triggers a fresh pair of builds", async t => {
  for (const artifacts of [[windows], [linux], [windows, { ...linux, expired: true }], [linux, { name: windows.name }]]) {
    assert.deepEqual(await plan(tag, lookup([main], artifacts)), rebuild);
  }
  assert.deepEqual(await plan(tag, lookup([])), rebuild);
  const warn = t.mock.method(console, "warn", () => {});
  assert.deepEqual(await plan(tag, { request() { throw Error("unavailable"); } }), rebuild);
  assert.equal(warn.mock.callCount(), 1);
});

test("a stalled main build cannot block a tag indefinitely", async () => {
  let elapsed = 0;
  const result = await plan(tag, {
    ...lookup([{ ...main, status: "in_progress" }]),
    wait: async ms => { elapsed += ms; },
  });
  assert.deepEqual(result, rebuild);
  assert.equal(elapsed, 5 * 60_000);
});

test("a simultaneous main push can finish before the tag starts a second build", async () => {
  const runs = [];
  let waits = 0;
  const result = await plan(tag, {
    ...lookup(runs),
    wait: async () => {
      waits++;
      runs[0] = waits === 1 ? { ...main, status: "queued" } : main;
    },
  });
  assert.equal(waits, 2);
  assert.deepEqual(result, { mode: "reuse", runId: main.id });
});
