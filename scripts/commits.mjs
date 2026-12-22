import { execFileSync } from "node:child_process";
import { pathToFileURL } from "node:url";

const sections = {
  feat: "Features", fix: "Fixes", perf: "Performance", revert: "Reverts",
  docs: "Documentation", refactor: "Maintenance", test: "Maintenance",
  build: "Maintenance", ci: "Maintenance", chore: "Maintenance", style: "Maintenance",
};

export function parse(message) {
  const [header, ...body] = message.split(/\r?\n/);
  const match = /^([a-z]+)(?:\(([a-z0-9][a-z0-9._/-]*)\))?(!)?: (\S.*)$/.exec(header);
  if (!match || !Object.hasOwn(sections, match[1])) {
    throw new Error("Expected a Conventional Commit such as feat(runtime): show token speed");
  }
  const [, type, scope, bang, title] = match;
  const migration = body.find(line => /^BREAKING[ -]CHANGE: \S/.test(line));
  return { type, scope, title, breaking: Boolean(bang || migration), migration: migration?.slice(17) };
}

export function notes(messages) {
  const groups = new Map(["Breaking changes", ...Object.values(sections)].map(name => [name, []]));
  for (const message of messages) {
    const { type, scope, title, breaking, migration } = parse(message);
    const line = (scope ? "**" + scope + "** " : "") + title;
    groups.get(breaking ? "Breaking changes" : sections[type])
      .push("- " + line + (migration ? " (" + migration + ")" : ""));
  }
  return [...groups].filter(([, lines]) => lines.length)
    .map(([name, lines]) => "## " + name + "\n\n" + lines.join("\n")).join("\n\n");
}

function git(...args) {
  return execFileSync("git", args, { encoding: "utf8" }).trimEnd();
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  if (process.argv[2] === "notes") {
    const tag = git("tag", "--merged", "HEAD", "--sort=-version:refname")
      .split("\n").find(name => /^v\d+\.\d+\.\d+$/.test(name));
    const log = git("log", "--no-merges", "-z", "--format=%B", tag ? tag + "..HEAD" : "HEAD");
    console.log(notes(log.split("\0").filter(Boolean)) || "No changes since " + tag);
  } else {
    parse(process.env.PR_TITLE ?? process.argv[2] ?? git("log", "-1", "--format=%s"));
  }
}
