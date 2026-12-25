import { Performance, Sparkline } from "./Performance";
import { useEffect, useMemo, useRef, useState } from "react";
import { Glyph } from "./Glyph";
import { queryGpuStats } from "./api";
import { startGpuPolling } from "./gpuPolling";
import type { ReqDoneEvent, ReqStartEvent, ThroughputEvent } from "./logstats";
import { parseStatLine } from "./logstats";
import type { BootstrapData, GpuStats, RuntimeStatus } from "./types";

const SERIES_MAX = 120;
const FEED_MAX = 40;

type TrackProps = {
  capabilities: BootstrapData["capabilities"];
  noLogs: boolean;
  logs: string[];
  status: RuntimeStatus;
};

type FeedEvent = ThroughputEvent | ReqStartEvent | ReqDoneEvent;

export function Track({ logs, status, noLogs, capabilities }: TrackProps) {
  const [samples, setSamples] = useState<GpuStats[] | null>([]);
  useEffect(() => startGpuPolling(queryGpuStats, sample => {
    setSamples(old => sample ? [...(old ?? []).slice(1 - SERIES_MAX), sample] : null);
  }), []);
  const gpu = samples?.at(-1);
  // Keep parsed results only for the current bounded snapshot.
  const previous = useRef(new Map<string, FeedEvent | null>());
  const parsed = useMemo(() => {
    const events = new Map<string, FeedEvent | null>();
    let throughput: ThroughputEvent | null = null;
    let lastStart: ReqStartEvent | null = null;
    let lastDone: ReqDoneEvent | null = null;
    let requests = 0;
    const feed: { seq: number; event: FeedEvent }[] = [];
    let seq = 0;
    const decodeSeries: number[] = [];
    const prefillSeries: number[] = [];
    const ttftSeries: number[] = [];
    const cacheSeries: number[] = [];
    const hostSeries: number[] = [];
    for (const line of noLogs ? [] : logs) {
      const event = previous.current.has(line)
        ? previous.current.get(line) ?? null : parseStatLine(line);
      events.set(line, event);
      if (!event) continue;
      feed.push({ seq: seq++, event });
      if (feed.length > FEED_MAX) feed.shift();
      switch (event.kind) {
        case "throughput":
          throughput = event;
          pushSeries(decodeSeries, event.decode);
          pushSeries(prefillSeries, event.prefill);
          pushSeries(hostSeries, event.hostPct);
          break;
        case "req-start":
          lastStart = event;
          break;
        case "req-done":
          if (event.slot !== undefined) {
            throughput = null;
            pushSeries(decodeSeries, event.decode);
          }
          lastDone = event;
          requests += 1;
          pushSeries(ttftSeries, event.ttftMs);
          pushSeries(cacheSeries, event.cachePct);
          break;
      }
    }
    return {
      events,
      throughput,
      lastStart,
      lastDone,
      requests,
      feed,
      decodeSeries,
      prefillSeries,
      ttftSeries,
      cacheSeries,
      hostSeries,
    };
  }, [logs, noLogs]);

  useEffect(() => { previous.current = parsed.events; }, [parsed.events]);
  const busy = parsed.throughput ? parsed.throughput.running > 0 : false;
  const numeric = noLogs || !!(status.backend && capabilities[status.backend]?.cli?.metrics);
  const online = status.phase === "ready" || status.phase === "connected";
  // While generating, show the engine's live 5s window. When idle that window
  // decays toward zero — fall back to the exact per-request numbers from the
  // last `req#N done` line instead.
  const decode = busy
    ? (parsed.throughput?.decode ?? parsed.lastDone?.decode ?? null)
    : (parsed.lastDone?.decode ?? parsed.throughput?.decode ?? null);
  const prefill = busy
    ? (parsed.throughput?.prefill ?? parsed.lastDone?.prefill ?? null)
    : (parsed.lastDone?.prefill ?? parsed.throughput?.prefill ?? null);

  const history = (key: Exclude<keyof GpuStats, "name">, scale = 1) =>
    (samples ?? []).flatMap(row => row[key] === null ? [] : [row[key] / scale]);

  return (
    <div className="track">
      <div className="track-head">
        <h3><Glyph name="track" />Inference</h3>
        <span>{numeric ? "Numeric metrics" : "Engine logs"}</span>
      </div>
      {numeric ? <Performance status={status} capabilities={capabilities} /> : <>
      <div className="track-readout">
        <div className="track-cell">
          <span>Engine</span>
          <strong>{online ? (status.backend ?? "External") : status.phase}</strong>
        </div>
        <div className="track-cell">
          <span>State</span>
          <strong className={busy ? "hot" : ""}>
            {!online ? "offline" : busy ? "generating" : parsed.throughput || parsed.lastDone ? "idle" : "unknown"}
          </strong>
        </div>
        <div className="track-cell">
          <span>Decode</span>
          <strong>
            {decode === null ? "—" : `${decode.toFixed(1)} tok/s`}
          </strong>
        </div>
        <div className="track-cell">
          <span>Prefill</span>
          <strong>
            {prefill === null ? "—" : `${prefill.toFixed(1)} tok/s`}
          </strong>
        </div>
        <div className="track-cell">
          <span>Requests</span>
          <strong>{parsed.feed.length ? parsed.requests : "—"}</strong>
        </div>
        <div className="track-cell">
          <span>Last req</span>
          <strong>
            {parsed.lastDone?.slot !== undefined
              ? "Slot " + parsed.lastDone.slot + " / " + parsed.lastDone.output + " tok"
              : parsed.lastDone
              ? `#${parsed.lastDone.req} · ${parsed.lastDone.output ?? 0} tok · ${
                  parsed.lastDone.totalS ?? 0
                }s`
              : "—"}
          </strong>
        </div>
      </div>

      <div className="track-plots">
        <Sparkline
          label="Decode"
          unit="tok/s"
          values={parsed.decodeSeries}
          live={busy}
        />
        <Sparkline
          label="Prefill"
          unit="tok/s"
          values={parsed.prefillSeries}
          live={busy}
        />
        <Sparkline
          label="TTFT"
          unit="ms"
          values={parsed.ttftSeries}
          live={busy}
        />
      </div>

      <div className="track-gauges">
        <Gauge
          label="KV cache hit"
          unit="%"
          values={parsed.cacheSeries}
          tone="good-high"
          live={busy}
        />
        <Gauge
          label="Host CPU"
          unit="%"
          values={parsed.hostSeries}
          tone="heat"
          live={online}
        />
      </div>

      </>}
      <div className="track-head">
        <h3><Glyph name="engines" />{gpu?.name ?? "GPU"}</h3>
        {gpu && <span>NVML · GPU 0{gpu.vramTotalMib ? " · " + (gpu.vramTotalMib / 1024).toFixed(1) + " GiB total" : ""}</span>}
      </div>
      {gpu ? (
        <div className="gpu-charts">
          <Sparkline label="VRAM used" unit="GiB" values={history("vramUsedMib", 1024)} live unavailable={gpu.vramUsedMib === null} />
          <Sparkline label="Utilization" unit="%" values={history("utilization")} live unavailable={gpu.utilization === null} />
          <Sparkline label="Temperature" unit="°C" values={history("temperatureC")} live unavailable={gpu.temperatureC === null} />
          <Sparkline label="Power" unit="W" values={history("powerW")} live unavailable={gpu.powerW === null} />
        </div>
      ) : (
        <p className="panel gpu-none">{samples === null ? "GPU telemetry unavailable. Check the NVIDIA driver and NVML support." : "Reading GPU sensors…"}</p>
      )}

      {!noLogs && <div className="track-feed">
        <div className="feed-head">
          <span>Event log</span>
          <span>{parsed.feed.length} events · newest first</span>
        </div>
        {parsed.feed.length === 0 && (
          <div className="track-empty">
            {online
              ? "Waiting for engine stats in the log stream…"
              : "Engine not connected."}
          </div>
        )}
        {parsed.feed
          .slice()
          .reverse()
          .map(({ seq, event }) => (
            <div key={seq} className={`track-line ${event.kind}`}>
              {describe(event)}
            </div>
          ))}
      </div>}
    </div>
  );
}

function pushSeries(series: number[], value: number | null) {
  if (value === null) return;
  series.push(value);
  if (series.length > SERIES_MAX) series.shift();
}

function Gauge({
  label,
  unit,
  values,
  tone,
  live,
}: {
  label: string;
  unit: string;
  values: number[];
  tone: "heat" | "good-high";
  live: boolean;
}) {
  const n = values.length;
  const last = n ? values[n - 1] : null;
  const min = n ? Math.min(...values) : null;
  const max = n ? Math.max(...values) : null;
  const avg = n ? values.reduce((a, b) => a + b, 0) / n : null;
  const pct = last === null ? 0 : Math.min(100, Math.max(0, last));
  const cls = ["gauge", tone, live && last !== null ? "live" : ""]
    .filter(Boolean)
    .join(" ");

  return (
    <div className={cls}>
      <div className="gauge-head">
        <span className="gauge-label">{label}</span>
        <span className="gauge-value">
          {last === null ? "—" : last.toFixed(1)}
          <em>{unit}</em>
        </span>
      </div>
      <div className="gauge-bar">
        <div
          className="gauge-fill"
          style={{ clipPath: `inset(0 ${(100 - pct).toFixed(2)}% 0 0)` }}
        />
        <div className="gauge-tip" style={{ left: `${pct.toFixed(2)}%` }} />
      </div>
      <div className="gauge-foot">
        <span>min {min === null ? "—" : min.toFixed(1)}</span>
        <span>avg {avg === null ? "—" : avg.toFixed(1)}</span>
        <span>max {max === null ? "—" : max.toFixed(1)}</span>
        <span>{n} pts</span>
      </div>
    </div>
  );
}

function describe(
  event: ThroughputEvent | ReqStartEvent | ReqDoneEvent,
): string {
  switch (event.kind) {
    case "throughput":
      return [
        `decode ${event.decode === null ? "—" : `${event.decode.toFixed(1)} tok/s`}`,
        event.prefill === null
          ? null
          : `prefill ${event.prefill.toFixed(1)} tok/s`,
        `running ${event.running}`,
        event.hostPct === null ? null : `host ${event.hostPct.toFixed(1)}%`,
      ]
        .filter(Boolean)
        .join(" · ");
    case "req-start":
      return `req#${event.req} started · ${event.messages ?? "?"} messages${
        event.thinking ? ` · thinking ${event.thinking}` : ""
      }`;
    case "req-done":
      return [
        event.slot === undefined ? "req#" + event.req + " done" : "Slot " + event.slot + " done",
        event.acceptance === undefined ? null : event.acceptance + "% accepted",
        event.draftLength === undefined ? null : event.draftLength + " tokens/window",
        event.output === null ? null : `${event.output} tok out`,
        event.ttftMs === null ? null : `TTFT ${event.ttftMs}ms`,
        event.totalS === null ? null : `total ${event.totalS}s`,
        event.cachePct === null ? null : `cache ${event.cachePct.toFixed(1)}%`,
        event.decode === null
          ? null
          : `decode ${event.decode.toFixed(1)} tok/s`,
      ]
        .filter(Boolean)
        .join(" · ");
  }
}
