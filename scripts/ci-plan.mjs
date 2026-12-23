import { execFileSync } from "node:child_process";
import { appendFileSync, readFileSync } from "node:fs";
import { setTimeout as sleep } from "node:timers/promises";
import { pathToFileURL } from "node:url";

// Only presentation changes can skip native PR builds. Engine data, shared
// TypeScript logic, dependencies, workflow changes and unknown paths stay full.
function presentationOnly(files) {
  return files.length > 0 && files.every(file =>
    /^(?:src\/.+\.(?:css|tsx)|index\.html|docs\/.+|.+\.md)$/.test(file));
}

function api(path) {
  return JSON.parse(execFileSync("gh", ["api", path], { encoding: "utf8", timeout: 10_000 }));
}

// Never promote a PR artifact, even if the source tree matches. Wait briefly
// for a simultaneous push to main, then fall back to a fresh pair of builds.
async function releaseRun({ repo, sha, request, wait }) {
  const base = `repos/${repo}/actions`;
  const query = `event=push&branch=main&head_sha=${sha}`;
  for (let attempt = 0; attempt <= 20; attempt++) {
    const { workflow_runs } = request(`${base}/workflows/check.yml/runs?${query}`);
    const run = workflow_runs.find(r => r.event === "push" && r.head_branch === "main"
      && r.head_sha === sha && r.repository?.full_name === repo && r.head_repository?.full_name === repo);
    if (run?.status === "completed") {
      if (run.conclusion !== "success" || !Number.isSafeInteger(run.id)) return;
      const { artifacts } = request(`${base}/runs/${run.id}/artifacts`);
      const names = artifacts.filter(a => a.expired === false).map(a => a.name);
      if (names.includes("portable-Windows") && names.includes("portable-Linux")) return run.id;
      return;
    }
    if (!run && attempt > 0) return;
    if (attempt < 20) await wait(15_000);
  }
}

function prFiles() {
  // Compare the synthetic merge to its first parent, including both sides of renames.
  return execFileSync("git", ["diff", "--no-renames", "--name-only", "-z", "HEAD^1", "HEAD"],
    { encoding: "utf8" }).split("\0").filter(Boolean);
}

export async function plan(env, { files = prFiles, request = api, wait = sleep } = {}) {
  if (env.GITHUB_EVENT_NAME === "pull_request" && presentationOnly(files())) {
    return { mode: "frontend" };
  }
  if (env.GITHUB_EVENT_NAME === "push" && env.GITHUB_REF_TYPE === "tag") {
    const version = JSON.parse(readFileSync("package.json", "utf8")).version;
    if (env.GITHUB_REF_NAME !== "v" + version) throw Error("Tag must match the application version");
    try {
      const run = await releaseRun({ repo: env.GITHUB_REPOSITORY, sha: env.GITHUB_SHA, request, wait });
      if (run) return { mode: "reuse", runId: run };
    } catch (error) {
      console.warn("Could not look up main artifacts, rebuilding.", error.message);
    }
  }
  return { mode: "desktop", runId: env.GITHUB_RUN_ID };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const { mode, runId } = await plan(process.env);
  console.log(mode === "reuse" ? `Using both archives from main run ${runId}` : `Running ${mode} checks`);
  appendFileSync(process.env.GITHUB_OUTPUT, `mode=${mode}\nrun_id=${runId ?? ""}\n`);
}
