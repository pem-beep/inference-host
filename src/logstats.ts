/**
 * Structured stats parsed from the engine's runtime log lines (the same lines
 * the Runtime console shows). NInfer logs look like:
 *
 *   ... INFO  throughput | 5.0s | prefill 296.6 tok/s (1,483 tok) | decode 67.6 tok/s (338 tok) | running 1 (decode-ready 1) | batch 1.00 | host 2.7% (137 ms)
 *   ... INFO  req#28 started | openai-chat stream | 77 messages | max output 16,384 | thinking xhigh | tools 17
 *   ... INFO  req#28 done | openai-chat | tool calls 2 | prompt 31,727 | output 2,049 | cache 30,244 (95.3%, turn closure) | TTFT 680 ms | total 12.7s | queue 64.3 ms | prefill 2.45k tok/s | decode 170.0 tok/s | dflash2 accepted 1,450/4,193 (34.6%)
 */
export type StatEvent =
  | {
      kind: "throughput";
      windowS: number | null;
      prefill: number | null;
      decode: number | null;
      running: number;
      hostPct: number | null;
    }
  | {
      kind: "req-start";
      req: number;
      messages: number | null;
      thinking: string | null;
    }
  | {
      kind: "req-done";
      slot?: number;
      acceptance?: number;
      draftLength?: number;
      req: number;
      prompt: number | null;
      output: number | null;
      ttftMs: number | null;
      totalS: number | null;
      queueMs: number | null;
      cachePct: number | null;
      prefill: number | null;
      decode: number | null;
    };

export type ThroughputEvent = Extract<StatEvent, { kind: "throughput" }>;
export type ReqStartEvent = Extract<StatEvent, { kind: "req-start" }>;
export type ReqDoneEvent = Extract<StatEvent, { kind: "req-done" }>;

/** Periodic throughput lines — the noisy ones filterable out of the console. */
const STAT_LINE = /\bthroughput \||\[server\]\s+live\s*\|/;

/** Log lines shown in the Runtime console given the stats toggle. */
export function visibleLogLines(logs: string[], showStats: boolean): string[] {
  return showStats ? logs : logs.filter((line) => !STAT_LINE.test(line));
}

/** First number in a fragment; handles `1,483`, `2.45k`, `680 ms`, `12.7s`. */
function firstNum(value: string): number | null {
  const match = value.match(/(\d[\d,]*(?:\.\d+)?)\s*(k)?/);
  if (!match) return null;
  const n = Number.parseFloat(match[1].replace(/,/g, ""));
  if (!Number.isFinite(n)) return null;
  return match[2] ? n * 1000 : n;
}

/** Map of `key value` fields from the parts after the head. */
function parseFields(parts: string[]): Map<string, string> {
  const fields = new Map<string, string>();
  for (const part of parts.slice(1)) {
    const i = part.indexOf(" ");
    fields.set(
      i === -1 ? part : part.slice(0, i),
      i === -1 ? "" : part.slice(i + 1).trim(),
    );
  }
  return fields;
}

/** First number of a named field, or null when absent. */
function fieldNum(fields: Map<string, string>, key: string): number | null {
  return fields.has(key) ? firstNum(fields.get(key)!) : null;
}

function parseThroughput(
  parts: string[],
  fields: Map<string, string>,
): StatEvent {
  return {
    kind: "throughput",
    windowS: firstNum(parts[1] ?? ""),
    prefill: fieldNum(fields, "prefill"),
    decode: fieldNum(fields, "decode"),
    running: fieldNum(fields, "running") ?? 0,
    hostPct: fieldNum(fields, "host"),
  };
}

function parseReqStart(
  head: string,
  parts: string[],
  fields: Map<string, string>,
): StatEvent | null {
  const started = head.match(/req#(\d+)\s+started/);
  if (!started) return null;
  const messagesPart = parts
    .slice(1)
    .find((part) => /^\d[\d,]*\s+messages$/.test(part));
  return {
    kind: "req-start",
    req: Number(started[1]),
    messages: messagesPart ? firstNum(messagesPart) : null,
    thinking: fields.get("thinking") ?? null,
  };
}

function parseReqDone(
  head: string,
  fields: Map<string, string>,
): StatEvent | null {
  const done = head.match(/req#(\d+)\s+done/);
  if (!done) return null;
  const cache = fields.get("cache");
  return {
    kind: "req-done",
    req: Number(done[1]),
    prompt: fieldNum(fields, "prompt"),
    output: fieldNum(fields, "output"),
    ttftMs: fieldNum(fields, "TTFT"),
    totalS: fieldNum(fields, "total"),
    queueMs: fieldNum(fields, "queue"),
    cachePct: cache ? firstNum(cache.match(/\(([\d.]+)%/)?.[1] ?? "") : null,
    prefill: fieldNum(fields, "prefill"),
    decode: fieldNum(fields, "decode"),
  };
}

export function parseStatLine(line: string): StatEvent | null {
  if (line.includes("[server]")) {
    const live = line.match(/\[server\]\s+live\s*\|(.+)\|\s*total\s+([\d.]+)t\/s/);
    if (live) return {
      kind: "throughput", decode: Number(live[2]), prefill: null, hostPct: null,
      running: live[1].match(/\bs\d+\s+tg=/g)?.length ?? 1, windowS: null,
    };
    const done = line.match(/\[server\]\s+s(\d+)\s+done\s+pp=(\d+)(?:\/(\d+)c)?\s+[\d.]+s\s+tg=(\d+)\s+([\d.]+)t\/s/);
    if (!done) return null;
    const prompt = Number(done[2]);
    const ttft = line.match(/\bttft=([\d.]+)s/);
    return {
      kind: "req-done", slot: Number(done[1]), req: 0,
      prompt, output: Number(done[4]), decode: Number(done[5]),
      cachePct: prompt && done[3] ? Number(done[3]) * 100 / prompt : null,
      ttftMs: ttft ? Math.round(Number(ttft[1]) * 1000) : null,
      acceptance: line.includes("acc=") ? Number(line.match(/\bacc=(\d+)%/)?.[1]) : undefined,
      draftLength: line.includes("dl=") ? Number(line.match(/\bdl=([\d.]+)/)?.[1]) : undefined,
      prefill: null, totalS: null, queueMs: null,
    };
  }
  if (!line.includes("throughput") && !line.includes("req#")) return null;
  const parts = line.split("|").map((part) => part.trim());
  const head = parts[0] ?? "";
  const fields = parseFields(parts);
  if (head.includes("throughput")) return parseThroughput(parts, fields);
  return parseReqStart(head, parts, fields) ?? parseReqDone(head, fields);
}
